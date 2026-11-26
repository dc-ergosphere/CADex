//! A resolved mechanism for exchange writers. Each installed part belongs to
//! exactly one rigid link. A joint joins two links along its local +Z axis.
use crate::{
    assemblies::datum,
    project::{Model, Project},
    viewer_motion,
};
use anyhow::{Context, Result, bail, ensure};
use glam::{DMat4, DVec3};
use serde::Serialize;
use std::collections::BTreeMap;

/// Row-major, right-handed rigid transformation; translations are millimetres.
pub type Transform = [f64; 16];

#[derive(Clone, Debug, Serialize)]
pub struct Mechanism {
    pub root: String,
    /// Link 0 is ground. Each joint's parent precedes its child.
    pub links: Vec<Link>,
    pub joints: Vec<Joint>,
    pub drives: Vec<ScrewDrive>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Link {
    /// Installed joint occurrence path, or "/" for ground.
    pub id: String,
    /// Link coordinates to assembly coordinates in the exported pose.
    pub world: Transform,
    pub leaves: Vec<Leaf>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Leaf {
    pub path: String,
    pub reference: String,
    /// Original part-definition coordinates to assembly coordinates.
    pub world: Transform,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Slider,
    Revolute,
}

impl Kind {
    fn motion(self, coordinate: f64) -> DMat4 {
        match self {
            Self::Slider => DMat4::from_translation(DVec3::Z * coordinate),
            Self::Revolute => DMat4::from_rotation_z(coordinate.to_radians()),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Joint {
    pub path: String,
    pub kind: Kind,
    pub parent: usize,
    pub child: usize,
    /// Fixed joint datum in the parent link, resolved at coordinate zero.
    pub parent_frame: Transform,
    /// Moving joint datum in the child link.
    pub child_frame: Transform,
    /// Absolute exported coordinate in mm (slider) or degrees (revolute).
    pub home: f64,
    /// Authored joint stops; an unbounded follower may still have a finite range.
    pub limits: Option<[f64; 2]>,
    /// Reachable joint coordinates over the controlling parameter's domain.
    pub range: [f64; 2],
    pub control: String,
    /// Joint-coordinate change per unit of the controlling parameter.
    pub scale: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct ScrewDrive {
    /// Indices in Mechanism.joints.
    pub slider: usize,
    pub revolute: usize,
    /// Signed change on the slider +Z per positive revolution on the rotary +Z.
    pub mm_per_revolution: f64,
}

fn matrix(rows: &Transform) -> DMat4 {
    DMat4::from_cols_array(rows).transpose()
}

fn rows(matrix: DMat4) -> Transform {
    matrix.transpose().to_cols_array()
}

struct Mounted {
    kind: Kind,
    world: DMat4,
    source: DMat4,
}

/// Enumerate even joints the viewer conservatively leaves static, so a partial
/// translation of an authored mechanism cannot appear to have succeeded.
fn mounted_joints(
    project: &Project,
    model: &Model,
    root: &str,
) -> Result<BTreeMap<String, Mounted>> {
    let definitions: BTreeMap<_, _> = project
        .assemblies
        .iter()
        .map(|a| (a["id"].as_str().unwrap(), a))
        .collect();
    ensure!(
        definitions.contains_key(root),
        "Motion exchange requires an assembly: {root}"
    );
    let mut mounted = BTreeMap::new();
    let mut pending = vec![(root.to_owned(), String::new(), DMat4::IDENTITY)];
    while let Some((owner, prefix, parent)) = pending.pop() {
        let instances = definitions[owner.as_str()]["instances"]
            .as_array()
            .context("Missing assembly instances")?;
        for (instance, child) in instances.iter().zip(model.children(&owner)?) {
            ensure!(
                instance["id"] == child.path.as_str(),
                "Inconsistent installed occurrence order for {owner}"
            );
            let world = parent * matrix(&child.transform);
            let path = format!("{prefix}{}", child.path);
            let mate = &instance["mate"];
            if let Some(kind) = mate["joint"]["kind"].as_str() {
                let kind = match kind {
                    "slider" => Kind::Slider,
                    "revolute" => Kind::Revolute,
                    _ => bail!("Unsupported joint kind {kind:?} at {path}"),
                };
                let source = datum(model.datums(&child.reference)?, mate["source"].as_str())
                    .map_err(anyhow::Error::msg)?;
                mounted.insert(
                    path.clone(),
                    Mounted {
                        kind,
                        world,
                        source,
                    },
                );
            }
            if definitions.contains_key(child.reference.as_str()) {
                pending.push((child.reference.clone(), format!("{path}/"), world));
            }
        }
    }
    Ok(mounted)
}

/// Supports independent linear and rotary joints and a signed rotation-to-
/// translation follower. Report other couplings explicitly so a destination
/// never receives spurious independent degrees of freedom.
fn screw_drives(joints: &[Joint]) -> Result<Vec<ScrewDrive>> {
    let mut by_control = BTreeMap::<&str, Vec<usize>>::new();
    for (i, joint) in joints.iter().enumerate() {
        by_control.entry(&joint.control).or_default().push(i);
    }
    let mut drives = Vec::new();
    for (control, group) in by_control {
        let (slider, revolute) = match *group.as_slice() {
            [_] => continue,
            [a, b] if joints[a].kind == Kind::Slider && joints[b].kind == Kind::Revolute => (a, b),
            [a, b] if joints[b].kind == Kind::Slider && joints[a].kind == Kind::Revolute => (b, a),
            _ => {
                bail!("Motion exchange does not support the joint combination driven by {control}")
            }
        };
        let mm_per_revolution = 360.0 * joints[slider].scale / joints[revolute].scale;
        ensure!(
            mm_per_revolution.is_finite() && mm_per_revolution != 0.0,
            "Invalid signed lead for {control}"
        );
        drives.push(ScrewDrive {
            slider,
            revolute,
            mm_per_revolution,
        });
    }
    Ok(drives)
}

/// Resolve the matching built model and source project at the exported pose.
/// For each joint, multiplying its parent world and parent frame by its
/// coordinate motion produces the child world times its child frame.
pub fn resolve(project: &Project, model: &Model, root: &str) -> Result<Mechanism> {
    let mut mounted = mounted_joints(project, model, root)?;
    ensure!(
        !mounted.is_empty(),
        "Assembly {root} has no installed motion joints"
    );
    let mut motion = viewer_motion::report(project, model, root)?.with_context(|| {
        format!(
            "No supported bounded motion coordinate in {root}; installed joints: {}",
            mounted.keys().cloned().collect::<Vec<_>>().join(", ")
        )
    })?;
    let controls: BTreeMap<_, _> = motion.controls.iter().map(|c| (c.id.as_str(), c)).collect();
    let all_leaves = model.leaves(root)?;
    let mut owners: BTreeMap<_, _> = all_leaves
        .iter()
        .map(|l| (l.path.as_str(), 0usize))
        .collect();
    let mut links = vec![Link {
        id: "/".into(),
        world: rows(DMat4::IDENTITY),
        leaves: Vec::new(),
    }];
    let mut joints = Vec::new();
    // Each parent moves its own geometry plus the complete set moved by a
    // nested joint. Peel off smaller sets from their current common owner.
    motion.joints.sort_by(|a, b| {
        b.leaves
            .len()
            .cmp(&a.leaves.len())
            .then(a.path.cmp(&b.path))
    });
    for joint in motion.joints {
        let path = &joint.path;
        let m = mounted
            .remove(path)
            .with_context(|| format!("Unrecognised joint {path}"))?;
        let first = joint
            .leaves
            .first()
            .with_context(|| format!("Joint {path} has no installed geometry"))?;
        let parent = *owners
            .get(first.as_str())
            .context("Missing installed leaf")?;
        let child = links.len();
        for leaf in &joint.leaves {
            let link = owners
                .get_mut(leaf.as_str())
                .context("Missing installed leaf")?;
            ensure!(
                *link == parent,
                "Joint {path} spans incompatible rigid links"
            );
            *link = child;
        }
        let [term] = joint.terms.as_slice() else {
            bail!("Unsupported motion coordinate at {path}");
        };
        let control = controls[term.control.as_str()];
        let mut range =
            [control.min, control.max].map(|q| joint.home + (q - control.value) * term.scale);
        ensure!(
            range.iter().all(|v| v.is_finite()),
            "Nonfinite joint range at {path}"
        );
        range.sort_by(f64::total_cmp);
        let parent_frame = matrix(&links[parent].world).inverse()
            * m.world
            * m.source
            * m.kind.motion(-joint.home);
        links.push(Link {
            id: path.clone(),
            world: rows(m.world),
            leaves: Vec::new(),
        });
        joints.push(Joint {
            path: path.clone(),
            kind: m.kind,
            parent,
            child,
            parent_frame: rows(parent_frame),
            child_frame: rows(m.source),
            home: joint.home,
            limits: joint.limits,
            range,
            control: term.control.clone(),
            scale: term.scale,
        });
    }
    ensure!(
        mounted.is_empty(),
        "Motion exchange cannot resolve the installed joints [{}] from bounded rigid-motion parameters",
        mounted.into_keys().collect::<Vec<_>>().join(", ")
    );
    for leaf in all_leaves {
        links[owners[leaf.path.as_str()]].leaves.push(Leaf {
            path: leaf.path.clone(),
            reference: leaf.reference.clone(),
            world: leaf.transform,
        });
    }
    ensure!(
        links.iter().all(|l| !l.leaves.is_empty()),
        "An installed rigid link has no part geometry"
    );
    let drives = screw_drives(&joints)?;
    Ok(Mechanism {
        root: root.to_owned(),
        links,
        joints,
        drives,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Reconstruct a distinct physical pose using only link membership, joint
    // frames, home and the signed per-control slopes from the exchange data.
    fn compare_pose(mechanism: &Mechanism, model: &Model, deltas: &[(&str, f64)]) {
        let mut posed = vec![DMat4::IDENTITY; mechanism.links.len()];
        for joint in &mechanism.joints {
            let delta = deltas
                .iter()
                .find(|(name, _)| *name == joint.control)
                .map_or(0.0, |(_, d)| *d);
            posed[joint.child] = posed[joint.parent]
                * matrix(&joint.parent_frame)
                * joint.kind.motion(joint.home + delta * joint.scale)
                * matrix(&joint.child_frame).inverse();
        }
        let actual: BTreeMap<_, _> = model
            .leaves(&mechanism.root)
            .unwrap()
            .iter()
            .map(|leaf| (leaf.path.as_str(), matrix(&leaf.transform)))
            .collect();
        for (link, pose) in mechanism.links.iter().zip(posed) {
            for leaf in &link.leaves {
                let predicted = pose * matrix(&link.world).inverse() * matrix(&leaf.world);
                assert!(
                    predicted.abs_diff_eq(actual[leaf.path.as_str()], 1e-9),
                    "{}",
                    leaf.path
                );
            }
        }
    }

    #[test]
    fn resolves_installed_x60_links_and_signed_feeds_through_nested_motion() {
        // Both X60 variants use identical assembly frames, even when the
        // spindle and nut are replaced with their detailed helical geometry.
        let mut project: Project =
            serde_json::from_str(include_str!("../examples/xy-stage.json")).unwrap();
        project.parameters.insert("x_position".into(), json!(29.75));
        project
            .parameters
            .insert("y_position".into(), json!(18.375));
        let mut model = Model::build(&project).unwrap();
        let mechanism = resolve(&project, &model, "xy_stage").unwrap();
        assert_eq!(
            (
                mechanism.links.len(),
                mechanism.joints.len(),
                mechanism.drives.len()
            ),
            (5, 4, 2)
        );
        assert_eq!(
            mechanism
                .links
                .iter()
                .map(|link| link.leaves.len())
                .sum::<usize>(),
            22
        );
        for drive in &mechanism.drives {
            assert_eq!(drive.mm_per_revolution, -1.);
            let slide = &mechanism.joints[drive.slider];
            let screw = &mechanism.joints[drive.revolute];
            assert_eq!(slide.parent, screw.parent);
            assert_eq!(screw.limits, None);
            assert_eq!(screw.range[1], 0.0);
            assert_eq!(screw.range[0], -360.0 * slide.range[1]);
        }
        let y = mechanism
            .joints
            .iter()
            .find(|j| j.path == "slide/upper/slide")
            .unwrap();
        assert_eq!(mechanism.links[y.parent].id, "slide");
        compare_pose(&mechanism, &model, &[]);
        project
            .parameters
            .insert("x_position".into(), json!(31.125));
        project.parameters.insert("y_position".into(), json!(17.75));
        model.place_assemblies(&project).unwrap();
        compare_pose(
            &mechanism,
            &model,
            &[("x_position", 1.375), ("y_position", -0.625)],
        );
    }

    #[test]
    fn independent_turn_and_slide_and_different_signed_lead() {
        let mut p: Project =
            serde_json::from_str(include_str!("../examples/rotary_slide.json")).unwrap();
        let mut model = Model::build(&p).unwrap();
        let independent = resolve(&p, &model, "rotary_slide").unwrap();
        assert!(independent.drives.is_empty());
        assert_eq!(independent.joints[1].parent, independent.joints[0].child);
        p.assemblies[0]["parameters"]["angle"] = json!(32.25);
        p.assemblies[0]["parameters"]["travel"] = json!(28.5);
        model.place_assemblies(&p).unwrap();
        compare_pose(
            &independent,
            &model,
            &[
                ("rotary_slide/travel", -13.5),
                ("rotary_slide/angle", 32.25),
            ],
        );

        p.assemblies[0]["instances"][2]["mate"]["joint"] =
            json!({"kind":"revolute","position":"180*travel"});
        model.place_assemblies(&p).unwrap();
        assert_eq!(
            resolve(&p, &model, "rotary_slide").unwrap().drives[0].mm_per_revolution,
            2.
        );
    }

    #[test]
    fn partial_motion_export_identifies_unsupported_joint() {
        let mut p: Project =
            serde_json::from_str(include_str!("../examples/rotary_slide.json")).unwrap();
        p.assemblies[0]["instances"][2]["mate"]["joint"]["position"] = json!("angle*angle");
        let model = Model::build(&p).unwrap();
        let e = resolve(&p, &model, "rotary_slide").unwrap_err().to_string();
        assert!(
            e.contains("cannot resolve the installed joints [arm]"),
            "{e}"
        );
    }
}
