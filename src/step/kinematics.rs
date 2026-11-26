//! AP242 Edition 2, ISO 10303-21. Pair frames are local to their respective
//! links. The shape associations identify actual installed product occurrences.
use super::{File, Product, product_tree, quote};
use crate::{
    motion_exchange::{Kind, Mechanism},
    project::Model,
};
use anyhow::{Context, Result, ensure};
use glam::{DMat4, DVec3};
use std::{collections::BTreeMap, io::Write};

pub(super) const HEADER: &str = concat!(
    "ISO-10303-21;\nHEADER;\n",
    "FILE_DESCRIPTION(('Assembly geometry and kinematic mechanism'),'2;1');\n",
    "FILE_NAME('CADex assembly','1979-01-01T00:00:00',('CADex'),('CADex'),",
    "'CADex AP242 mechanism writer','CADex','');\n",
    "FILE_SCHEMA(('AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF { 1 0 10303 442 3 1 4 }'));\nENDSEC;\n",
);

fn matrix(row_major: &[f64; 16]) -> DMat4 {
    DMat4::from_cols_array(row_major).transpose()
}

fn refs(ids: &[usize]) -> String {
    ids.iter()
        .map(|id| format!("#{id}"))
        .collect::<Vec<_>>()
        .join(",")
}

#[derive(Clone, Copy)]
struct Usage {
    id: usize,
    product: Product,
}

/// Resolve an installed path rather than just a leaf definition. In particular,
/// two installations of the same nested module may move on independent axes.
fn installed_usages(
    file: &mut File,
    model: &Model,
    root: &str,
    defs: &BTreeMap<String, Product>,
) -> Result<BTreeMap<String, Usage>> {
    let mut result = BTreeMap::new();
    let root_def = defs[root].definition;
    let mut pending = vec![(root.to_owned(), String::new(), None::<usize>)];
    while let Some((parent, prefix, upper)) = pending.pop() {
        for child in model.children(&parent)? {
            let path = if prefix.is_empty() {
                child.path.clone()
            } else {
                format!("{prefix}/{}", child.path)
            };
            let direct = file.usages[&(defs[&parent].definition, child.path.clone())];
            let product = defs[&child.reference];
            let id = if let Some(upper) = upper {
                let name = quote(&path);
                file.add(format!("SPECIFIED_HIGHER_USAGE_OCCURRENCE({name},{name},$,#{root_def},#{},$,#{upper},#{direct})",product.definition))
            } else {
                direct
            };
            if model.children(&child.reference)?.is_empty() {
                result.insert(path, Usage { id, product });
            } else {
                pending.push((child.reference.clone(), path, Some(id)));
            }
        }
    }
    Ok(result)
}

struct Body {
    name: String,
    world: DMat4,
    link: usize,
    frames: Vec<usize>,
    usage: Usage,
    context: usize,
}

enum Motion {
    Fixed,
    Slider {
        range: [f64; 2],
        home: f64,
    },
    Revolute {
        range: [f64; 2],
        home: f64,
        actuated: bool,
    },
    Screw {
        pitch: f64,
    },
}

struct Pair {
    endpoints: [usize; 2],
    joint: usize,
    operator: usize,
    name: String,
    state: Option<usize>,
}

struct Graph {
    bodies: Vec<Body>,
    // Each CADex rigid group uses its first physical link as a representative.
    representative: Vec<usize>,
    pairs: Vec<Pair>,
}

impl Graph {
    fn new(
        file: &mut File,
        mechanism: &Mechanism,
        usages: &BTreeMap<String, Usage>,
    ) -> Result<Self> {
        let mut graph = Self {
            bodies: Vec::new(),
            representative: Vec::new(),
            pairs: Vec::new(),
        };
        for group in &mechanism.links {
            let first = graph.bodies.len();
            graph.representative.push(first);
            ensure!(
                !group.leaves.is_empty(),
                "Rigid link {} has no occurrence geometry",
                group.id
            );
            for leaf in &group.leaves {
                let usage = *usages
                    .get(&leaf.path)
                    .with_context(|| format!("Missing STEP product usage for {}", leaf.path))?;
                let world = matrix(&leaf.world);
                let current = graph.bodies.len();
                let link = file.add(format!("KINEMATIC_LINK({})", quote(&leaf.path)));
                graph.bodies.push(Body {
                    name: leaf.path.clone(),
                    world,
                    link,
                    usage,
                    frames: Vec::new(),
                    context: usage.product.context,
                });
                if current != first {
                    graph.add_pair(
                        file,
                        &format!("fixed {}", leaf.path),
                        [first, current],
                        [world, world],
                        Motion::Fixed,
                    );
                }
            }
        }
        Ok(graph)
    }

    fn add_pair(
        &mut self,
        file: &mut File,
        label: &str,
        endpoints: [usize; 2],
        worlds: [DMat4; 2],
        motion: Motion,
    ) {
        let [a, b] = endpoints;
        let name = quote(label);
        let joint = file.add(format!(
            "KINEMATIC_JOINT({name},#{},#{})",
            self.bodies[a].link, self.bodies[b].link
        ));
        let mut frames = [0; 2];
        for (i, endpoint) in endpoints.into_iter().enumerate() {
            let body = &mut self.bodies[endpoint];
            let local = body.world.inverse() * worlds[i];
            frames[i] = file.axis(local.transpose().to_cols_array());
            body.frames.push(frames[i]);
        }
        // The second, inherited name was redeclared DERIVE in kinematic_pair.
        let common = format!("{name},*,$,#{},#{},#{joint}", frames[0], frames[1]);
        let (entity, state) = match motion {
            Motion::Fixed => (
                format!("FULLY_CONSTRAINED_PAIR({common},*,*,*,*,*,*)"),
                None,
            ),
            Motion::Slider {
                range: [lo, hi],
                home,
            } => {
                // Use explicit TZ freedom: specialized prismatic_pair's derived
                // TX flag disagrees with Part 105's description of the common Z.
                (
                    format!(
                        "LOW_ORDER_KINEMATIC_PAIR_WITH_RANGE({common},.F.,.F.,.T.,.F.,.F.,.F.,$,$,$,$,$,$,$,$,$,$,{lo:.16E},{hi:.16E})"
                    ),
                    Some((
                        "LOW_ORDER_KINEMATIC_PAIR_VALUE",
                        format!("0.,0.,{home:.16E},0.,0.,0."),
                    )),
                )
            }
            Motion::Revolute {
                range: [lo, hi],
                home,
                actuated,
            } => {
                let limits = format!("{:.16E},{:.16E}", lo.to_radians(), hi.to_radians());
                let entity = if actuated {
                    // Two incomparable subtypes of kinematic_pair require the
                    // Part 21 external mapping, with partial records in name order.
                    format!(
                        "( ACTUATED_KINEMATIC_PAIR($,$,$,$,$,.BIDIRECTIONAL.) GEOMETRIC_REPRESENTATION_ITEM() ITEM_DEFINED_TRANSFORMATION(*,$,#{},#{}) KINEMATIC_PAIR(#{joint}) LOW_ORDER_KINEMATIC_PAIR(*,*,*,*,*,*) REPRESENTATION_ITEM({name}) REVOLUTE_PAIR() REVOLUTE_PAIR_WITH_RANGE({limits}) )",
                        frames[0], frames[1]
                    )
                } else {
                    format!("REVOLUTE_PAIR_WITH_RANGE({common},*,*,*,*,*,*,{limits})")
                };
                (
                    entity,
                    Some(("REVOLUTE_PAIR_VALUE", format!("{:.16E}", home.to_radians()))),
                )
            }
            Motion::Screw { pitch } => (
                format!("SCREW_PAIR({common},{pitch:.16E})"),
                Some(("SCREW_PAIR_VALUE", "0.".into())),
            ),
        };
        let operator = file.add(entity);
        let state = state.map(|(typ, val)| file.add(format!("{typ}({name},#{operator},{val})")));
        self.pairs.push(Pair {
            endpoints,
            joint,
            operator,
            name,
            state,
        });
    }

    fn add_authored_pairs(&mut self, file: &mut File, m: &Mechanism) -> Result<()> {
        for (index, joint) in m.joints.iter().enumerate() {
            let frames = [
                matrix(&m.links[joint.parent].world) * matrix(&joint.parent_frame),
                matrix(&m.links[joint.child].world) * matrix(&joint.child_frame),
            ];
            let motion = match joint.kind {
                Kind::Slider => Motion::Slider {
                    range: joint.range,
                    home: joint.home,
                },
                Kind::Revolute => Motion::Revolute {
                    range: joint.range,
                    home: joint.home,
                    actuated: m.drives.iter().any(|drive| drive.revolute == index),
                },
            };
            self.add_pair(
                file,
                &joint.path,
                [
                    self.representative[joint.parent],
                    self.representative[joint.child],
                ],
                frames,
                motion,
            );
        }
        for drive in &m.drives {
            let spin = &m.joints[drive.revolute];
            let slide = &m.joints[drive.slider];
            ensure!(
                spin.parent == slide.parent,
                "Screw drive requires a common supporting link"
            );
            let screw_frame = matrix(&m.links[spin.parent].world) * matrix(&spin.parent_frame);
            let slide_frame = matrix(&m.links[slide.parent].world) * matrix(&slide.parent_frame);
            let alignment = screw_frame
                .transform_vector3(DVec3::Z)
                .dot(slide_frame.transform_vector3(DVec3::Z));
            ensure!(
                (alignment.abs() - 1.).abs() < 1e-9,
                "Screw drive {} and {} requires parallel axes",
                spin.path,
                slide.path
            );
            // From rotating spindle to translating nut the relative rotation is
            // the negative of the spindle's bearing rotation. Both local screw
            // frames have this same world pose at export, giving zero relative
            // rotation and displacement at the chosen assembly position.
            let pitch = -drive.mm_per_revolution * alignment.signum();
            self.add_pair(
                file,
                &format!("{} to {}", spin.path, slide.path),
                [
                    self.representative[spin.child],
                    self.representative[slide.child],
                ],
                [screw_frame, screw_frame],
                Motion::Screw { pitch },
            );
        }
        Ok(())
    }

    fn emit(mut self, file: &mut File, root: Product, name: &str) -> Result<()> {
        // Transformed representations must have distinct contexts. Occurrences
        // of a shared part normally use its original local geometry coordinates.
        // Clone a context only where a physical pair joins two such copies.
        for p in &self.pairs {
            let [a, b] = p.endpoints;
            if self.bodies[a].context == self.bodies[b].context {
                self.bodies[b].context = file.add(file.records[self.bodies[b].context - 1].clone());
            }
        }
        let mut representations = Vec::new();
        for mut body in self.bodies {
            let name = quote(&body.name);
            let usage = body.usage;
            let body_origin = if usage.product.context != body.context {
                let origin = file.axis(DMat4::IDENTITY.to_cols_array());
                body.frames.push(origin);
                Some(origin)
            } else {
                None
            };
            ensure!(
                !body.frames.is_empty(),
                "Isolated kinematic link {}",
                body.name
            );
            let items = refs(&body.frames);
            let rep = file.add(format!(
                "RIGID_LINK_REPRESENTATION({name},({items}),#{},#{})",
                body.context, body.link
            ));
            representations.push(rep);
            let shape = usage.product.representation;
            let association = if let Some(origin) = body_origin {
                let transform = file.add(format!(
                    "ITEM_DEFINED_TRANSFORMATION('',$,#{origin},#{})",
                    usage.product.origin
                ));
                file.add(format!("( KINEMATIC_LINK_REPRESENTATION_ASSOCIATION() REPRESENTATION_RELATIONSHIP({name},$,#{rep},#{shape}) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#{transform}) )"))
            } else {
                file.add(format!(
                    "KINEMATIC_LINK_REPRESENTATION_ASSOCIATION({name},$,#{rep},#{shape})"
                ))
            };
            let property = file.add(format!(
                "PRODUCT_DEFINITION_RELATIONSHIP_KINEMATICS({name},$,#{})",
                usage.id
            ));
            file.add(format!(
                "CONTEXT_DEPENDENT_KINEMATIC_LINK_REPRESENTATION(#{association},#{property})"
            ));
        }
        let mut joints = Vec::new();
        let mut relations = Vec::new();
        let mut states = Vec::new();
        for p in self.pairs {
            let [a, b] = p.endpoints;
            let relation = file.add(format!(
                "PAIR_REPRESENTATION_RELATIONSHIP({0},{0},$,#{1},#{2},#{3})",
                p.name, representations[a], representations[b], p.operator
            ));
            joints.push(p.joint);
            relations.push(relation);
            states.extend(p.state);
        }
        let name = quote(name);
        let topology = file.add(format!(
            "KINEMATIC_TOPOLOGY_STRUCTURE({name},({}),#{})",
            refs(&joints),
            root.context
        ));
        let mechanism = file.add(format!(
            "MECHANISM_REPRESENTATION({name},({}),#{},#{topology})",
            refs(&relations),
            root.context
        ));
        let prop = file.add(format!(
            "PRODUCT_DEFINITION_KINEMATICS({name},$,#{})",
            root.definition
        ));
        file.add(format!(
            "KINEMATIC_PROPERTY_MECHANISM_REPRESENTATION(#{prop},#{mechanism},#{})",
            representations[self.representative[0]]
        ));
        file.add(format!(
            "MECHANISM_STATE_REPRESENTATION('exported pose',({}),*,#{mechanism})",
            refs(&states)
        ));
        Ok(())
    }
}

/// Exchange product geometry and native AP242 mechanism records in one Part 21
/// file. The standard geometry-only export remains available via `step::write`.
pub fn write_ap242_motion(
    model: &Model,
    root: &str,
    mechanism: &Mechanism,
    out: impl Write,
) -> Result<()> {
    ensure!(
        mechanism.root == root && !mechanism.joints.is_empty(),
        "AP242 motion export requires a resolved mechanism for {root}"
    );
    let (mut file, defs) = product_tree(model, root, true)?;
    let root_product = defs[root];
    let usages = installed_usages(&mut file, model, root, &defs)?;
    let mut graph = Graph::new(&mut file, mechanism, &usages)?;
    graph.add_authored_pairs(&mut file, mechanism)?;
    graph.emit(&mut file, root_product, root)?;
    file.emit(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{kernel::Shape, motion_exchange, project::Project, step};
    use serde_json::json;

    #[test]
    fn screw_drives_preserve_kinematic_pairs_actuation_and_nested_occurrences() {
        let p: Project =
            serde_json::from_str(include_str!("../../examples/xy-stage.json")).unwrap();
        let model = Model::build(&p).unwrap();
        let mechanism = motion_exchange::resolve(&p, &model, "xy_stage").unwrap();
        let mut bytes = Vec::new();
        write_ap242_motion(&model, "xy_stage", &mechanism, &mut bytes).unwrap();
        let text = std::str::from_utf8(&bytes).unwrap();
        assert_eq!(
            text.matches("ACTUATED_KINEMATIC_PAIR($,$,$,$,$,.BIDIRECTIONAL.)")
                .count(),
            2
        );
        assert_eq!(text.matches(" = SCREW_PAIR(").count(), 2);
        assert_eq!(text.matches(" = FULLY_CONSTRAINED_PAIR(").count(), 17);
        assert_eq!(text.matches(" = RIGID_LINK_REPRESENTATION(").count(), 22);
        assert!(text.contains("SPECIFIED_HIGHER_USAGE_OCCURRENCE('slide/upper/spindle'"));
        for line in text.lines().filter(|line| line.contains(" = SCREW_PAIR(")) {
            // Physical thread is right handed. The relative screw pair and the
            // grounded spindle's effect on carriage travel have opposite signs.
            assert!(line.ends_with(",1.0000000000000000E0);"), "{line}");
        }
        let read = Shape(step::read_solids(bytes.as_slice()).unwrap());
        step::verify_roundtrip(&model, "xy_stage", &read).unwrap();
    }

    #[test]
    fn one_shared_part_in_two_moving_instances_keeps_distinct_contexts_and_readable_shapes() {
        let p: Project = serde_json::from_value(json!({
            "format":"cadex/1", "units":"mm",
            "parts":[{"id":"bar","features":[{"id":"stock","op":"box","size":[5,4,3]}]}],
            "assemblies":[{"id":"stand","parameters":{"travel":17},"instances":[
                {"id":"fixed","ref":"bar"},
                {"id":"rider","ref":"bar","mate":{"to":"fixed","joint":{"kind":"slider","position":"travel","limits":[0,40]}}}
            ]}]
        })).unwrap();
        let model = Model::build(&p).unwrap();
        let mechanism = motion_exchange::resolve(&p, &model, "stand").unwrap();
        let mut bytes = Vec::new();
        write_ap242_motion(&model, "stand", &mechanism, &mut bytes).unwrap();
        let text = std::str::from_utf8(&bytes).unwrap();
        assert_eq!(
            text.matches("CONTEXT_DEPENDENT_KINEMATIC_LINK_REPRESENTATION(")
                .count(),
            2
        );
        assert_eq!(text.matches("KINEMATIC_JOINT(").count(), 1);
        assert!(
            text.contains(
                "KINEMATIC_LINK_REPRESENTATION_ASSOCIATION() REPRESENTATION_RELATIONSHIP("
            )
        );
        assert!(text.contains("LOW_ORDER_KINEMATIC_PAIR_WITH_RANGE('rider',*,"));
        assert!(text.contains("LOW_ORDER_KINEMATIC_PAIR_VALUE('rider'"));
        let read = Shape(step::read_solids(bytes.as_slice()).unwrap());
        step::verify_roundtrip(&model, "stand", &read).unwrap();
    }
}
