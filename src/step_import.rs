//! Reconstruct named product usage and rigid STEP assembly placements.
mod records;
use crate::project::{self, Project};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use cadrum::Solid;
use glam::{DMat3, DQuat, DVec3};
use records::{File, Id, id, label, list};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

fn arg<'a>(args: &[&'a str], n: usize) -> Result<&'a str> {
    args.get(n).copied().context("Missing STEP entity argument")
}
fn num(s: &str) -> Result<f64> {
    let n = s.replace(['D', 'd'], "E").parse::<f64>()?;
    ensure!(n.is_finite(), "Invalid STEP number");
    Ok(n)
}
fn vector(file: &File, id: Id, kind: &str) -> Result<DVec3> {
    let args = file.get(id)?.args(kind)?;
    let values = list(arg(&args, 1)?)?;
    ensure!(values.len() == 3, "Expected 3D STEP coordinates");
    Ok(DVec3::new(
        num(values[0])?,
        num(values[1])?,
        num(values[2])?,
    ))
}
fn context_unit(file: &File, rep: Id) -> Result<f64> {
    let r = file.get(rep)?;
    let args = r.args(r.kind)?;
    let context = file.get(id(arg(&args, 2)?)?)?;
    let assigned = context.args("GLOBAL_UNIT_ASSIGNED_CONTEXT")?;
    let mut lengths = vec![];
    for item in list(arg(&assigned, 0)?)? {
        let unit = id(item)?;
        if file.get(unit)?.args("LENGTH_UNIT").is_ok() {
            lengths.push(unit);
        }
    }
    let [mut unit] = lengths[..] else {
        bail!("Expected one STEP length unit")
    };
    let mut scale = 1000.;
    let mut seen = BTreeSet::new();
    loop {
        ensure!(seen.insert(unit), "Cyclic STEP length unit");
        let u = file.get(unit)?;
        if let Ok(s) = u.args("SI_UNIT") {
            ensure!(arg(&s, 1)? == ".METRE.", "Unsupported STEP SI length unit");
            return Ok(scale
                * match arg(&s, 0)? {
                    "$" => 1.,
                    ".MILLI." => 1e-3,
                    ".CENTI." => 1e-2,
                    ".DECI." => 1e-1,
                    ".MICRO." => 1e-6,
                    ".KILO." => 1e3,
                    _ => bail!("Unsupported STEP length prefix"),
                });
        }
        let cb = u.args("CONVERSION_BASED_UNIT")?;
        let measure = file.get(id(arg(&cb, 1)?)?)?;
        let m = measure
            .args("LENGTH_MEASURE_WITH_UNIT")
            .or_else(|_| measure.args("MEASURE_WITH_UNIT"))?;
        let value = arg(&m, 0)?
            .strip_prefix("LENGTH_MEASURE(")
            .and_then(|v| v.strip_suffix(')'))
            .context("Expected STEP length conversion")?;
        let ratio = num(value)?;
        ensure!(ratio > 0., "Nonpositive STEP length conversion");
        scale *= ratio;
        unit = id(arg(&m, 1)?)?;
    }
}

#[derive(Clone, Copy)]
struct Pose {
    rot: DQuat,
    pos: DVec3,
}
impl Pose {
    fn compose(self, other: Self) -> Self {
        Self {
            rot: (self.rot * other.rot).normalize(),
            pos: self.pos + self.rot * other.pos,
        }
    }
    fn inverse(self) -> Self {
        let rot = self.rot.conjugate();
        Self {
            rot,
            pos: rot * (-self.pos),
        }
    }
}
fn axis(file: &File, k: Id, units: f64) -> Result<Pose> {
    let a = file.get(k)?.args("AXIS2_PLACEMENT_3D")?;
    let pos = vector(file, id(arg(&a, 1)?)?, "CARTESIAN_POINT")? * units;
    let direction = |s: &str, default: DVec3| -> Result<DVec3> {
        if s == "$" {
            Ok(default)
        } else {
            vector(file, id(s)?, "DIRECTION")?
                .try_normalize()
                .context("Zero STEP direction")
        }
    };
    let z = direction(arg(&a, 2)?, DVec3::Z)?;
    let x = direction(
        arg(&a, 3)?,
        if z.cross(DVec3::X).length() > 1e-10 {
            DVec3::X
        } else {
            DVec3::Y
        },
    )?;
    let x = (x - z * x.dot(z))
        .try_normalize()
        .context("Parallel STEP placement axes")?;
    let rot = DQuat::from_mat3(&DMat3::from_cols(x, z.cross(x), z)).normalize();
    ensure!(
        pos.is_finite() && rot.is_finite(),
        "Nonfinite STEP placement"
    );
    Ok(Pose { rot, pos })
}

struct Product {
    name: String,
    rep: Id,
    sdr: Id,
}
struct Usage {
    name: String,
    child: Id,
    pose: Pose,
}
fn products(file: &File) -> Result<BTreeMap<Id, Product>> {
    let mut products = BTreeMap::new();
    for sdr in file.of("SHAPE_DEFINITION_REPRESENTATION") {
        let s = file.get(sdr)?.args("SHAPE_DEFINITION_REPRESENTATION")?;
        let pds = file.get(id(arg(&s, 0)?)?)?;
        if pds.kind != "PRODUCT_DEFINITION_SHAPE" {
            continue;
        }
        let d = id(arg(&pds.args(pds.kind)?, 2)?)?;
        let def = file.get(d)?;
        if def.kind != "PRODUCT_DEFINITION" {
            continue;
        }
        let f = file.get(id(arg(&def.args(def.kind)?, 2)?)?)?;
        ensure!(
            f.kind.starts_with("PRODUCT_DEFINITION_FORMATION"),
            "Unsupported STEP product formation"
        );
        let pr = file.get(id(arg(&f.args(f.kind)?, 2)?)?)?.args("PRODUCT")?;
        let mut name = label(arg(&pr, 1)?)?;
        if name.trim().is_empty() {
            name = label(arg(&pr, 0)?)?;
        }
        ensure!(
            products
                .insert(
                    d,
                    Product {
                        name,
                        rep: id(arg(&s, 1)?)?,
                        sdr
                    }
                )
                .is_none(),
            "Multiple representations for STEP product #{d}"
        );
    }
    Ok(products)
}

fn usages(file: &File, products: &BTreeMap<Id, Product>) -> Result<BTreeMap<Id, Vec<Usage>>> {
    let mut seen = BTreeSet::new();
    let mut out = BTreeMap::<Id, Vec<Usage>>::new();
    for rel in file.of("CONTEXT_DEPENDENT_SHAPE_REPRESENTATION") {
        let c = file
            .get(rel)?
            .args("CONTEXT_DEPENDENT_SHAPE_REPRESENTATION")?;
        let pds = file
            .get(id(arg(&c, 1)?)?)?
            .args("PRODUCT_DEFINITION_SHAPE")?;
        let usage = id(arg(&pds, 2)?)?;
        let n = file.get(usage)?.args("NEXT_ASSEMBLY_USAGE_OCCURRENCE")?;
        ensure!(
            seen.insert(usage),
            "Multiple shape transforms for STEP usage #{usage}"
        );
        let parent = id(arg(&n, 3)?)?;
        let child = id(arg(&n, 4)?)?;
        let parent_rep = products
            .get(&parent)
            .context("Unknown STEP parent product")?
            .rep;
        let child_rep = products
            .get(&child)
            .context("Unknown STEP child product")?
            .rep;
        let relation = file.get(id(arg(&c, 0)?)?)?;
        let rr = relation.args("REPRESENTATION_RELATIONSHIP")?;
        let first = id(arg(&rr, 2)?)?;
        let second = id(arg(&rr, 3)?)?;
        ensure!(
            (first == child_rep && second == parent_rep)
                || (first == parent_rep && second == child_rep),
            "STEP context relationship disagrees with product structure"
        );
        let rw = relation.args("REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION")?;
        let tr = file
            .get(id(arg(&rw, 0)?)?)?
            .args("ITEM_DEFINED_TRANSFORMATION")?;
        let a = axis(file, id(arg(&tr, 2)?)?, context_unit(file, first)?)?;
        let b = axis(file, id(arg(&tr, 3)?)?, context_unit(file, second)?)?;
        // OCCT reads an item-defined transform as the second coordinate frame
        // expressed in the first (gp_Trsf::SetTransformation(second, first)).
        let map = a.inverse().compose(b);
        let mut name = label(arg(&n, 1)?)?;
        if name.trim().is_empty() {
            name = label(arg(&n, 5)?)?;
        }
        if name.trim().is_empty() {
            name = label(arg(&n, 0)?)?;
        }
        out.entry(parent).or_default().push(Usage {
            name,
            child,
            pose: if first == child_rep {
                map
            } else {
                map.inverse()
            },
        });
    }
    ensure!(
        seen.len() == file.of("NEXT_ASSEMBLY_USAGE_OCCURRENCE").len(),
        "STEP usage without a supported context transform"
    );
    Ok(out)
}

#[derive(Default)]
struct Batch {
    parts: Vec<Value>,
    assemblies: Vec<Value>,
    assets: BTreeMap<String, String>,
}
impl Batch {
    fn asset(&mut self, bytes: &[u8]) -> String {
        let key = format!("{:x}", Sha256::digest(bytes));
        self.assets
            .entry(key.clone())
            .or_insert_with(|| STANDARD.encode(bytes));
        key
    }
    fn part(&mut self, name: &str, label: &str, key: &str, index: usize) {
        self.parts.push(json!({"id":name,"step_product_name":label,"source":{"step_asset":key,"solid_index":index},"features":[]}));
    }
    fn assembly(&mut self, name: &str, label: &str, instances: Vec<Value>) {
        self.assemblies
            .push(json!({"id":name,"step_product_name":label,"instances":instances}));
    }
}
fn allocate(name: &str, used: &mut BTreeSet<String>) -> String {
    let mut base = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect::<String>();
    if !base.starts_with(|c: char| c.is_ascii_alphabetic()) {
        base.insert_str(0, "part_");
    }
    base.truncate(64);
    if project::id(&json!({"id":base})).is_err() {
        base.push('_');
    }
    let mut id = base.clone();
    let mut n = 1;
    while !used.insert(id.to_ascii_lowercase()) {
        n += 1;
        let suffix = format!("_{n}");
        id = format!("{}{suffix}", &base[..base.len().min(64 - suffix.len())]);
    }
    id
}

fn occurrence_name(name: &str, default: &str, used: &mut BTreeSet<String>) -> String {
    let base = if name.trim().is_empty() {
        default
    } else {
        name
    };
    let base = base.replace('/', "∕");
    let mut name = base.clone();
    let mut n = 1;
    while !used.insert(name.clone()) {
        n += 1;
        name = format!("{base}_{n}");
    }
    name
}

fn leaf_bytes(file: &File, prod: &Product) -> Result<Vec<u8>> {
    let mut roots = vec![prod.sdr];
    // Some AP203 writers bridge a generic representation to its B-rep using
    // an untransformed SHAPE_REPRESENTATION_RELATIONSHIP.
    let mut selected = BTreeSet::from([prod.rep]);
    let mut rels = Vec::new();
    for rel in file.of("SHAPE_REPRESENTATION_RELATIONSHIP") {
        let a = file.get(rel)?.args("SHAPE_REPRESENTATION_RELATIONSHIP")?;
        rels.push((rel, id(arg(&a, 2)?)?, id(arg(&a, 3)?)?));
    }
    loop {
        let old = selected.len();
        for &(rel, a, b) in &rels {
            if selected.contains(&a) || selected.contains(&b) {
                roots.push(rel);
                selected.insert(a);
                selected.insert(b);
            }
        }
        if selected.len() == old {
            break;
        }
    }
    let mut replacements = BTreeMap::new();
    for rep in selected {
        let record = file.get(rep)?;
        let args = record.args(record.kind)?;
        let mut geometry = vec![];
        let mut axes = vec![];
        for item in list(arg(&args, 1)?)? {
            if file.get(id(item)?)?.kind == "AXIS2_PLACEMENT_3D" {
                axes.push(item);
            } else {
                geometry.push(item);
            }
        }
        if axes.is_empty() {
            continue;
        }
        // The standalone STEP reader applies a top-level placement from a
        // representation's auxiliary axes. Inside an assembly those axes are
        // referenced by usages. Keep the B-rep in its definition coordinates.
        if geometry.is_empty() {
            let mut origin = None;
            for item in axes {
                let frame = axis(file, id(item)?, 1.)?;
                if frame.pos == DVec3::ZERO
                    && frame.rot.angle_between(DQuat::IDENTITY).abs() < 1e-12
                {
                    origin = Some(item);
                    break;
                }
            }
            geometry.push(
                origin.context("Auxiliary-only leaf representation without an identity frame")?,
            );
        }
        replacements.insert(
            rep,
            format!(
                "{}({},({}),{})",
                record.kind,
                arg(&args, 0)?,
                geometry.join(","),
                arg(&args, 2)?
            ),
        );
    }
    file.subset(roots, &replacements)
}

fn structured(
    file: &File,
    root_name: &str,
    master: &[u8],
    flat: &[Solid],
    mut used: BTreeSet<String>,
) -> Result<(Batch, &'static str)> {
    let prods = products(file)?;
    let children = usages(file, &prods)?;
    if children.is_empty() && prods.len() == 1 && flat.len() == 1 {
        let mut batch = Batch::default();
        let key = batch.asset(master);
        let product = prods.values().next().unwrap();
        batch.part(root_name, &product.name, &key, 0);
        return Ok((batch, "single_part"));
    }
    ensure!(
        !children.is_empty(),
        "No supported named assembly relationships"
    );
    let mut roots: BTreeSet<_> = prods.keys().copied().collect();
    for u in children.values().flatten() {
        roots.remove(&u.child);
    }
    ensure!(roots.len() == 1, "Expected a single named assembly root");
    let root = *roots.first().unwrap();
    let mut names = BTreeMap::from([(root, root_name.to_string())]);
    for (&key, p) in &prods {
        if key != root {
            names.insert(key, allocate(&p.name, &mut used));
        }
    }
    let mut batch = Batch::default();
    let mut solids = BTreeMap::new();
    for (&key, p) in &prods {
        let name = &names[&key];
        if let Some(occ) = children.get(&key) {
            let mut ids = BTreeSet::new();
            let mut instances = vec![];
            for u in occ {
                let reference = &names[&u.child];
                let used_name = occurrence_name(&u.name, reference, &mut ids);
                let (axis, angle) = u.pose.rot.to_axis_angle();
                let mut inst =
                    json!({"id":used_name,"ref":reference,"translation":u.pose.pos.to_array()});
                if angle.abs() > 1e-13 {
                    inst["rotation"] = json!({"axis":axis.to_array(),"degrees":angle.to_degrees()});
                }
                instances.push(inst);
            }
            batch.assembly(name, &p.name, instances);
        } else {
            let bytes = leaf_bytes(file, p)?;
            let s = Solid::read_step(&mut bytes.as_slice())?;
            ensure!(
                s.len() == 1,
                "STEP product {} has {} solids",
                p.name,
                s.len()
            );
            solids.insert(key, s.into_iter().next().unwrap());
            let hash = batch.asset(&bytes);
            batch.part(name, &p.name, &hash, 0);
        }
    }
    // Topological order detects disconnected cycles before expanding occurrences.
    let mut done: BTreeSet<_> = solids.keys().copied().collect();
    while done.len() < prods.len() {
        let old = done.len();
        for (&k, items) in &children {
            if items.iter().all(|u| done.contains(&u.child)) {
                done.insert(k);
            }
        }
        ensure!(done.len() > old, "Cyclic STEP assembly structure");
    }
    verify(&children, &solids, root, flat)?;
    Ok((batch, "preserved"))
}

struct Signature {
    center: DVec3,
    volume: f64,
    area: f64,
    low: DVec3,
    high: DVec3,
}
impl Signature {
    fn from(s: &Solid) -> Self {
        let [lo, hi] = s.bounding_box();
        Self {
            center: DVec3::from_array(s.center().to_array()),
            volume: s.volume(),
            area: s.area(),
            low: DVec3::from_array(lo.to_array()),
            high: DVec3::from_array(hi.to_array()),
        }
    }
    fn matches(&self, r: &Self) -> bool {
        let tol = 2e-5 + (self.high - self.low).length() * 1e-8;
        self.center.distance(r.center) < tol
            && self.low.distance(r.low) < tol
            && self.high.distance(r.high) < tol
            && (self.volume - r.volume).abs() < 1e-6 + self.volume.abs() * 1e-8
            && (self.area - r.area).abs() < 1e-6 + self.area.abs() * 1e-8
    }
}

fn verify(
    children: &BTreeMap<Id, Vec<Usage>>,
    solids: &BTreeMap<Id, Solid>,
    root: Id,
    flat: &[Solid],
) -> Result<()> {
    let mut remaining: Vec<_> = flat.iter().map(Signature::from).collect();
    let mut stack = vec![(
        root,
        Pose {
            rot: DQuat::IDENTITY,
            pos: DVec3::ZERO,
        },
    )];
    while let Some((id, pose)) = stack.pop() {
        if let Some(items) = children.get(&id) {
            stack.extend(items.iter().map(|u| (u.child, pose.compose(u.pose))));
            ensure!(
                stack.len() <= remaining.len(),
                "STEP hierarchy and kernel disagree on occurrence count"
            );
        } else {
            let mut s = solids[&id].clone();
            let (axis, angle) = pose.rot.to_axis_angle();
            if angle.abs() > 1e-13 {
                s = s.rotate(
                    cadrum::DVec3::ZERO,
                    cadrum::DVec3::from_array(axis.to_array()),
                    angle,
                );
            }
            s = s.translate(cadrum::DVec3::from_array(pose.pos.to_array()));
            let sig = Signature::from(&s);
            let idx = remaining
                .iter()
                .position(|r| sig.matches(r))
                .context("Assembly placement disagrees with kernel-translated geometry")?;
            remaining.swap_remove(idx);
        }
    }
    ensure!(
        remaining.is_empty(),
        "STEP hierarchy does not account for every kernel solid"
    );
    Ok(())
}

/// Keep the original STEP master in every case. Unsupported product structures
/// use OCCT's placed solids and report the reason to the command caller.
pub fn import(project: &mut Project, name: &str, bytes: &[u8]) -> Result<Value> {
    project::id(&json!({"id":name}))?;
    let mut used: BTreeSet<_> = project
        .parts
        .iter()
        .chain(&project.assemblies)
        .filter_map(|o| o["id"].as_str())
        .map(str::to_ascii_lowercase)
        .collect();
    ensure!(
        used.insert(name.to_ascii_lowercase()),
        "Object {name} already exists"
    );
    let flat = Solid::read_step(&mut &bytes[..])?;
    ensure!(!flat.is_empty(), "STEP contains no solids");
    let parsed = records::clean(bytes)
        .and_then(|text| structured(&File::parse(&text)?, name, bytes, &flat, used.clone()));
    let (mut batch, mode, reason) = match parsed {
        Ok((b, mode)) => (b, mode, None),
        Err(e) => {
            let mut b = Batch::default();
            let key = b.asset(bytes);
            let mut inst = vec![];
            for i in 0..flat.len() {
                let n = if flat.len() == 1 {
                    name.into()
                } else {
                    allocate(&format!("{name}_{}", i + 1), &mut used)
                };
                b.part(&n, &n, &key, i);
                inst.push(json!({"id":n,"ref":n}));
            }
            if flat.len() > 1 {
                b.assembly(name, name, inst);
            }
            (b, "flattened", Some(format!("{e:#}")))
        }
    };
    let key = batch.asset(bytes);
    let root = batch
        .assemblies
        .iter_mut()
        .chain(&mut batch.parts)
        .find(|spec| spec["id"] == name)
        .context("Imported STEP root is missing")?;
    root["step_import"] = json!({"step_asset":key,"hierarchy":mode,"fallback_reason":reason});
    let result = json!({"root":name,"parts":batch.parts.iter().map(|v|&v["id"]).collect::<Vec<_>>(),
        "assemblies":batch.assemblies.iter().map(|v|&v["id"]).collect::<Vec<_>>(),"step_asset":key,
        "hierarchy":mode,"fallback_reason":reason,"solid_occurrences":flat.len()});
    project.parts.extend(batch.parts);
    project.assemblies.extend(batch.assemblies);
    project.step_assets.extend(batch.assets);
    Ok(result)
}
