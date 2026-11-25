use crate::{
    assemblies::{self, Definition, Occurrence},
    kernel::Shape,
    parts,
};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use cadrum::Solid;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub format: String,
    pub units: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub materials: BTreeMap<String, crate::mass::Material>,
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub parameters: serde_json::Map<String, Value>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub configurations: BTreeMap<String, crate::configurations::Configuration>,
    /// Embedded, content-addressed STEP masters keep projects portable.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub step_assets: BTreeMap<String, String>,
    #[serde(default)]
    pub parts: Vec<Value>,
    #[serde(default)]
    pub assemblies: Vec<Value>,
    #[serde(default)]
    pub drawings: Vec<Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hole_setups: Vec<Value>,
    #[serde(default)]
    pub checks: Vec<Value>,
}

pub fn empty() -> Project {
    Project {
        format: "cadex/1".into(),
        units: "mm".into(),
        materials: Default::default(),
        parameters: Default::default(),
        configurations: Default::default(),
        step_assets: BTreeMap::new(),
        parts: vec![],
        assemblies: vec![],
        drawings: vec![],
        hole_setups: vec![],
        checks: vec![],
    }
}

pub fn import_step(p: &mut Project, name: &str, bytes: &[u8]) -> Result<Value> {
    crate::step_import::import(p, name, bytes)
}

pub fn id(v: &Value) -> Result<&str> {
    let s = v["id"].as_str().context("Expected an id string")?;
    validate_id(s)?;
    Ok(s)
}

pub(crate) fn validate_id(s: &str) -> Result<()> {
    ensure!(
        s.len() <= 64
            && s.starts_with(|c: char| c.is_ascii_alphabetic())
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-'),
        "Invalid id {s:?}"
    );
    let u = s.to_ascii_uppercase();
    ensure!(
        !matches!(u.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            && !(u.len() == 4
                && (u.starts_with("COM") || u.starts_with("LPT"))
                && u.as_bytes()[3].is_ascii_digit()),
        "Reserved id {s}"
    );
    Ok(())
}
struct Object {
    step_product_name: String,
    shape: Shape,
    datums: Value,
    datum_selections: Value,
    parameters: Value,
    leaves: Option<Vec<Occurrence>>,
    children: Vec<Occurrence>,
}
pub struct Model {
    threads: BTreeMap<String, Vec<crate::threads::Thread>>,
    objects: BTreeMap<String, Object>,
    purchases: BTreeMap<String, crate::purchasing::Purchase>,
}

#[derive(Debug)]
pub struct CheckFailure(pub Value);

impl std::fmt::Display for CheckFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let r = &self.0;
        let text = |key: &str| r[key].as_str().unwrap_or("?");
        let name = text("id");
        if text("metric") == "rack_mesh" {
            return write!(f, "Rack mesh {name} failed: {}", r["failed_criteria"]);
        }
        if text("metric") == "thread_interface" {
            return write!(
                f,
                "Thread interface {name} failed: {}",
                r["failed_criteria"]
            );
        }
        if text("metric") == "tolerance_stack_mm" {
            write!(
                f,
                "Check {name} failed on {} with worst-case range [{}, {}] mm",
                text("ref"),
                r["minimum_mm"],
                r["maximum_mm"]
            )?;
            for violation in r["violations"].as_array().into_iter().flatten() {
                write!(
                    f,
                    ", {} limit {} mm missed by {} mm",
                    violation["bound"].as_str().unwrap_or("?"),
                    violation["limit_mm"],
                    violation["shortfall_mm"]
                )?;
            }
            return Ok(());
        }
        if text("metric") == "rotary_clearance_mm" {
            let sample = &r["closest_observed"];
            return write!(
                f,
                "Check {name} {} for {} and {} about {}. Observed {} mm at {} degrees, required {} mm. Sector lower bound {} mm ({})",
                text("status"),
                text("first"),
                text("second"),
                text("revolute"),
                sample["distance_mm"],
                sample["angle_deg"],
                r["minimum_mm"],
                r["lower_bound_mm"],
                text("reason")
            );
        }
        if text("metric") == "workspace_clearance_mm" {
            let sample = &r["closest_observed"];
            return write!(
                f,
                "Check {name} {} for {} and {} under sliders {}. Observed {} mm at {} mm, required {} mm. Workspace lower bound {} mm, least proven rectangle {} mm ({})",
                text("status"),
                text("first"),
                text("second"),
                r["sliders"],
                sample["distance_mm"],
                sample["positions_mm"],
                r["minimum_mm"],
                r["lower_bound_mm"],
                r["least_proven_rectangle_mm"],
                text("reason")
            );
        }
        if text("metric") == "travel_clearance_mm" {
            let sample = &r["closest_observed"];
            write!(
                f,
                "Check {name} {} for {}: {} and {}, slider {}. Observed {} mm at {} mm, required minimum {} mm. Range lower bound {} mm, least proven interval {} mm ({})",
                text("status"),
                text("ref"),
                text("first"),
                text("second"),
                text("slider"),
                sample["distance_mm"],
                sample["position_mm"],
                r["minimum_mm"],
                r["lower_bound_mm"],
                r["least_proven_interval_mm"],
                text("reason")
            )
        } else if r.get("minimum").is_some() || r.get("maximum").is_some() {
            write!(
                f,
                "Check {name} on {}: measured {} {}",
                text("ref"),
                r["actual"],
                text("metric")
            )?;
            if r.get("first").is_some() && r.get("second").is_some() {
                write!(f, " between {} and {}", text("first"), text("second"))?;
            }
            if let Some(lo) = r.get("minimum") {
                write!(f, ", required minimum {lo}")?;
            }
            if let Some(hi) = r.get("maximum") {
                write!(f, ", required maximum {hi}")?;
            }
            Ok(())
        } else {
            write!(
                f,
                "Check {name}: measured {}, expected {} ± {}",
                r["actual"], r["expected"], r["tolerance"]
            )
        }
    }
}
impl std::error::Error for CheckFailure {}

fn parameter_scope(project: &Project, spec: &Value) -> Result<Value> {
    let global = crate::parameters::resolve(
        &Default::default(),
        Some(&Value::Object(project.parameters.clone())),
    )?;
    crate::parameters::resolve(global.as_object().unwrap(), spec.get("parameters"))
}

pub fn evaluated_spec(project: &Project, spec: &Value) -> Result<Value> {
    let local = parameter_scope(project, spec)?;
    let mut result = crate::parameters::substitute(spec, &local)?;
    result["parameters"] = local;
    Ok(result)
}

/// Topologically order definition-space parts without requiring declaration order.
/// Rigid assemblies are deliberately outside this graph.
pub(crate) fn ordered_parts(specs: &[Value]) -> Result<Vec<(&Value, BTreeSet<&str>)>> {
    let names: BTreeMap<_, _> = specs
        .iter()
        .enumerate()
        .map(|(i, s)| Ok((id(s)?, i)))
        .collect::<Result<_>>()?;
    let mut references = Vec::with_capacity(specs.len());
    let mut dependents = vec![Vec::new(); specs.len()];
    let mut remaining = vec![0; specs.len()];
    let mut ready = VecDeque::new();
    for (i, spec) in specs.iter().enumerate() {
        let child = id(spec)?;
        let refs = parts::references(spec).with_context(|| format!("Part {child}"))?;
        for &parent in &refs {
            let &p = names
                .get(parent)
                .with_context(|| format!("Part {child} references missing part {parent}"))?;
            dependents[p].push(i);
        }
        remaining[i] = refs.len();
        if refs.is_empty() {
            ready.push_back(i);
        }
        references.push(refs);
    }
    let mut ordered = Vec::with_capacity(specs.len());
    while let Some(i) = ready.pop_front() {
        ordered.push((&specs[i], std::mem::take(&mut references[i])));
        for &child in &dependents[i] {
            remaining[child] -= 1;
            if remaining[child] == 0 {
                ready.push_back(child);
            }
        }
    }
    if ordered.len() != specs.len() {
        let blocked: Vec<_> = remaining
            .iter()
            .enumerate()
            .filter(|(_, n)| **n > 0)
            .map(|(i, _)| &specs[i]["id"])
            .collect();
        bail!("Cycle in part dependencies, blocked parts {blocked:?}");
    }
    Ok(ordered)
}

/// The same shop mark identifies a configuration on its drawing, installation sheet and cut list.
pub(crate) fn drawing_number(
    number: Option<&Value>,
    params: &Value,
    fallback: &str,
) -> Result<String> {
    let Some(number) = number else {
        return Ok(fallback.to_owned());
    };
    if let Some(mark) = number.as_str() {
        return Ok(mark.to_owned());
    }
    let evaluated = crate::parameters::substitute(number, params)?;
    let fragments = evaluated
        .as_array()
        .context("drawing.number must be text or an array of text and dimensions")?;
    let mut mark = String::new();
    for fragment in fragments {
        match fragment {
            Value::String(text) => mark.push_str(text),
            Value::Number(n) if n.is_f64() => {
                let value = n.as_f64().context("Invalid drawing.number dimension")?;
                mark.push_str(&if value == 0. {
                    "0".into()
                } else {
                    value.to_string()
                });
            }
            Value::Number(n) => mark.push_str(&n.to_string()),
            _ => bail!("A drawing.number fragment must be text or a dimension"),
        }
    }
    ensure!(
        !mark.is_empty(),
        "A templated drawing.number must produce a nonempty mark"
    );
    Ok(mark)
}

fn drawing_subject<'a>(project: &'a Project, drawing: &Value) -> Result<&'a Value> {
    project
        .parts
        .iter()
        .chain(&project.assemblies)
        .find(|v| v["id"] == drawing["ref"])
        .with_context(|| format!("Unresolved drawing ref {}", drawing["ref"]))
}

fn referenced_mark(project: &Project, fragment: &Value) -> Result<String> {
    let target_id = fragment["drawing_number"]
        .as_str()
        .context("drawing_number requires a drawing ID as text")?;
    ensure!(
        fragment.as_object().is_some_and(|map| map.len() == 1),
        "A drawing_number reference must contain only drawing_number"
    );
    let target = project
        .drawings
        .iter()
        .find(|sheet| sheet["id"] == target_id)
        .with_context(|| format!("Unknown referenced drawing {target_id:?}"))?;
    // Resolve only the target's mark. Drawings may legitimately cite each other.
    let params = parameter_scope(project, drawing_subject(project, target)?)?;
    let mark = drawing_number(target.get("number"), &params, target_id)?;
    ensure!(
        !mark.trim().is_empty(),
        "Referenced drawing {target_id:?} has an empty number"
    );
    Ok(mark)
}

fn resolve_text_fragments(project: &Project, entry: &mut Value, precision: usize) -> Result<()> {
    let Some(fragments) = entry.as_array() else {
        return Ok(());
    };
    let mut line = String::new();
    for (index, fragment) in fragments.iter().enumerate() {
        if let Some(text) = fragment.as_str() {
            line.push_str(text);
        } else if let Some(number) = fragment.as_f64() {
            use std::fmt::Write;
            write!(line, "{number:.precision$}")?;
        } else if let Some(target) = fragment.get("hole_setup_number") {
            ensure!(
                fragment.as_object().is_some_and(|o| o.len() == 1),
                "hole_setup_number must be the only field"
            );
            let setup = crate::hole_map::definition(
                project,
                target
                    .as_str()
                    .context("hole_setup_number requires an ID")?,
            )?;
            line.push_str(crate::hole_map::number(setup)?);
        } else if fragment.get("drawing_number").is_some() {
            line.push_str(
                &referenced_mark(project, fragment)
                    .with_context(|| format!("fragment[{index}]"))?,
            );
        } else {
            bail!("fragment[{index}] requires text, a dimension, or a drawing_number reference");
        }
    }
    *entry = Value::String(line);
    Ok(())
}

/// Explicit expression objects let drawing anchors follow feature parameters
/// while leaving numeric text in machining notes exactly as authored.
pub fn resolve_drawing(project: &Project, drawing: &Value) -> Result<Value> {
    let source = drawing_subject(project, drawing)?;
    let evaluated = evaluated_spec(project, source)?;
    let mut resolved = crate::parameters::substitute(drawing, &evaluated["parameters"])?;
    if let Some(number) = drawing.get("number") {
        resolved["number"] = json!(drawing_number(Some(number), &evaluated["parameters"], "")?);
    }
    // Numeric fragments have already been evaluated in the subject's parameter scope.
    // Keep ordinary authored notes verbatim, including tolerances and instructions.
    let precision = resolved["precision"].as_u64().unwrap_or(2);
    ensure!(precision <= 6, "Expected drawing precision between 0 and 6");
    let precision = precision as usize;
    if let Some(notes) = resolved.get_mut("notes").and_then(Value::as_array_mut) {
        for (index, note) in notes.iter_mut().enumerate() {
            resolve_text_fragments(project, note, precision)
                .with_context(|| format!("drawing.notes[{index}]"))?;
        }
    }
    for field in ["title", "material", "finish", "tolerance"] {
        if let Some(entry) = resolved.get_mut(field) {
            resolve_text_fragments(project, entry, precision)
                .with_context(|| format!("drawing.{field}"))?;
        }
    }
    if let Some(callouts) = resolved.get_mut("callouts").and_then(Value::as_array_mut) {
        for (index, callout) in callouts.iter_mut().enumerate() {
            if let Some(entry) = callout.get_mut("text") {
                resolve_text_fragments(project, entry, precision)
                    .with_context(|| format!("drawing.callouts[{index}].text"))?;
            }
        }
    }
    crate::gears::annotate_drawing(&evaluated, &mut resolved)?;
    if let Some(material) = source["material_id"]
        .as_str()
        .and_then(|id| project.materials.get(id))
        && resolved.get("material").is_none()
    {
        resolved["material"] = json!(material.name);
    }
    Ok(resolved)
}

impl Model {
    fn definitions(&self) -> BTreeMap<String, Definition<'_>> {
        self.objects
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    Definition {
                        shape: &v.shape,
                        datums: &v.datums,
                        leaves: v.leaves.as_deref(),
                    },
                )
            })
            .collect()
    }
    pub fn build(p: &Project) -> Result<Self> {
        let mut model = Self::build_parts(p)?;
        model.place_assemblies(p)?;
        Ok(model)
    }

    /// Build definition-space parts once. Assembly parameters have no path
    /// back into part parameters or embedded STEP masters.
    pub(crate) fn build_parts(p: &Project) -> Result<Self> {
        ensure!(
            p.format == "cadex/1" && p.units == "mm",
            "Expected cadex/1 format and mm units"
        );
        crate::configurations::catalog(p)?;
        crate::mass::validate(p)?;
        for list in [
            p.parts.iter().chain(&p.assemblies).collect::<Vec<_>>(),
            p.drawings.iter().collect(),
            p.hole_setups.iter().collect(),
            p.checks.iter().collect(),
        ] {
            let mut used = BTreeSet::new();
            for item in list {
                ensure!(
                    used.insert(id(item)?.to_ascii_lowercase()),
                    "Duplicate id {}",
                    id(item)?
                );
            }
        }
        let mut model = Self {
            threads: BTreeMap::new(),
            objects: BTreeMap::new(),
            purchases: BTreeMap::new(),
        };
        for definition in p.parts.iter().chain(&p.assemblies) {
            if let Some(purchase) = crate::purchasing::Purchase::from_definition(definition)? {
                model.purchases.insert(id(definition)?.to_owned(), purchase);
            }
        }
        crate::step_repair::verify_embedded_assets(p)?;
        let mut assets = BTreeMap::<String, Vec<Solid>>::new();
        crate::parameters::resolve(
            &Default::default(),
            Some(&Value::Object(p.parameters.clone())),
        )?;
        let evaluated = p
            .parts
            .iter()
            .map(|s| evaluated_spec(p, s))
            .collect::<Result<Vec<_>>>()?;
        for (spec, refs) in ordered_parts(&evaluated)? {
            let name = id(spec)?;
            let base = if let Some(source) =
                spec.get("source").filter(|s| s.get("step_asset").is_some())
            {
                let hash = source["step_asset"]
                    .as_str()
                    .context("Missing step_asset")?;
                let i = source["solid_index"]
                    .as_u64()
                    .context("Missing solid_index")? as usize;
                if !assets.contains_key(hash) {
                    let bytes =
                        STANDARD.decode(p.step_assets.get(hash).context("Unknown STEP asset")?)?;
                    ensure!(
                        format!("{:x}", Sha256::digest(&bytes)) == hash,
                        "STEP asset hash mismatch"
                    );
                    assets.insert(hash.to_owned(), crate::step::read_solids(bytes.as_slice())?);
                }
                Some(
                    assets[hash]
                        .get(i)
                        .context("STEP solid_index out of bounds")?
                        .clone(),
                )
            } else {
                None
            };
            let links = refs
                .into_iter()
                .map(|key| Ok((key, model.shape(key)?)))
                .collect::<Result<BTreeMap<_, _>>>()?;
            let shape = Shape(vec![
                parts::build_part_with_links(spec, base, &links)
                    .with_context(|| format!("Part {name}"))?,
            ]);
            let (datums, datum_selections) = parts::resolve_part_datums(spec, Some(&shape.0[0]))
                .with_context(|| format!("Part {name}"))?;
            assemblies::validate_datums(&datums).map_err(anyhow::Error::msg)?;
            let threads =
                crate::threads::build(spec, &shape.0[0]).with_context(|| format!("Part {name}"))?;
            if !threads.is_empty() {
                model.threads.insert(name.to_owned(), threads);
            }
            model.objects.insert(
                name.into(),
                Object {
                    step_product_name: spec
                        .get("step_product_name")
                        .and_then(Value::as_str)
                        .unwrap_or(name)
                        .into(),
                    shape,
                    datums,
                    datum_selections,
                    parameters: spec["parameters"].clone(),
                    leaves: None,
                    children: vec![],
                },
            );
        }
        Ok(model)
    }

    /// Re-evaluate instance placements using the original part definitions.
    /// The caller may vary assembly-local parameters between poses.
    pub(crate) fn place_assemblies(&mut self, p: &Project) -> Result<()> {
        self.objects.retain(|_, object| object.leaves.is_none());
        let mut pending = p
            .assemblies
            .iter()
            .map(|s| evaluated_spec(p, s))
            .collect::<Result<Vec<_>>>()?;
        while !pending.is_empty() {
            let mut rest = Vec::new();
            let count = pending.len();
            for spec in pending {
                let name = id(&spec)?;
                let instances = spec["instances"]
                    .as_array()
                    .context("Expected assembly instances")?;
                if instances
                    .iter()
                    .any(|i| !self.objects.contains_key(i["ref"].as_str().unwrap_or("")))
                {
                    rest.push(spec);
                    continue;
                }
                let a = assemblies::build_assembly(&spec, &self.definitions())
                    .map_err(anyhow::Error::msg)
                    .with_context(|| format!("Assembly {name}"))?;
                self.objects.insert(
                    name.into(),
                    Object {
                        step_product_name: spec
                            .get("step_product_name")
                            .and_then(Value::as_str)
                            .unwrap_or(name)
                            .into(),
                        shape: a.shape,
                        parameters: spec["parameters"].clone(),
                        datums: spec["datums"].clone(),
                        datum_selections: Value::Null,
                        leaves: Some(a.leaves),
                        children: a.children,
                    },
                );
            }
            ensure!(
                count > rest.len(),
                "Unresolved or cyclic assembly references: {:?}",
                rest.iter().map(|v| &v["id"]).collect::<Vec<_>>()
            );
            pending = rest;
        }
        for sheet in &p.drawings {
            self.shape(sheet["ref"].as_str().context("Missing drawing ref")?)?;
        }
        Ok(())
    }
    pub fn ids(&self) -> Vec<&String> {
        self.objects.keys().collect()
    }
    pub fn product_name(&self, name: &str) -> Result<&str> {
        Ok(&self
            .objects
            .get(name)
            .context("Unknown object")?
            .step_product_name)
    }
    pub fn children(&self, name: &str) -> Result<&[Occurrence]> {
        Ok(&self.objects.get(name).context("Unknown object")?.children)
    }
    pub(crate) fn datums(&self, name: &str) -> Result<&Value> {
        Ok(&self.objects.get(name).context("Unknown object")?.datums)
    }
    pub(crate) fn datum_selections(&self, name: &str) -> Result<&Value> {
        Ok(&self
            .objects
            .get(name)
            .context("Unknown object")?
            .datum_selections)
    }
    pub(crate) fn parameters(&self, name: &str) -> Result<&Value> {
        Ok(&self
            .objects
            .get(name)
            .with_context(|| format!("Unknown object {name}"))?
            .parameters)
    }
    pub fn shape(&self, name: &str) -> Result<&Shape> {
        Ok(&self
            .objects
            .get(name)
            .with_context(|| format!("Unknown object {name}"))?
            .shape)
    }
    pub fn leaves(&self, name: &str) -> Result<&[Occurrence]> {
        self.objects
            .get(name)
            .and_then(|o| o.leaves.as_deref())
            .with_context(|| format!("Expected an assembly id, got {name}"))
    }
    pub fn bom(&self, name: &str) -> Result<Value> {
        if !self.purchases.contains_key(name) {
            self.leaves(name)?;
        }
        let mut rows = Vec::new();
        for (name, qty) in crate::purchasing::Order::for_object(self, name)?.quantities {
            let mut row = json!({"ref":name,"quantity":qty});
            if let Some(purchase) = self.purchases.get(name) {
                row["purchase"] = json!(purchase);
            }
            rows.push(row);
        }
        Ok(Value::Array(rows))
    }
    pub fn physical_bom(&self, name: &str) -> Result<Value> {
        let object = self
            .objects
            .get(name)
            .with_context(|| format!("Unknown object {name}"))?;
        Ok(match &object.leaves {
            Some(leaves) => assemblies::bill_of_materials(leaves),
            None => json!([{"ref":name,"quantity":1}]),
        })
    }
    pub fn part_threads(&self, part: &str) -> &[crate::threads::Thread] {
        self.threads.get(part).map(Vec::as_slice).unwrap_or(&[])
    }
    pub fn purchases(&self) -> &BTreeMap<String, crate::purchasing::Purchase> {
        &self.purchases
    }
    pub fn clashes(&self, name: &str) -> Result<Value> {
        assemblies::inspect_interferences(self.leaves(name)?, &self.definitions(), 1e-6)
            .map_err(anyhow::Error::msg)
    }
    fn evaluate_check(&self, p: &Project, c: &Value) -> Result<Value> {
        let name = id(c)?;
        let object = c["ref"].as_str().context("Expected check ref")?;
        let metric = c["metric"].as_str().context("Expected check metric")?;
        if metric == "rack_mesh" {
            return crate::gears::rack_mesh::report(p, self, c);
        }
        if metric == "thread_interface" {
            return crate::threads::interface_check(self, c);
        }
        if metric == "tolerance_stack_mm" {
            return crate::tolerance_stack::report(self, c);
        }
        let mut check = c.clone();
        if matches!(metric, "axis_angle_deg" | "axis_offset_mm") {
            for (occurrence, point) in [("first", "first_point"), ("second", "second_point")] {
                let path = c[occurrence]
                    .as_str()
                    .with_context(|| format!("Expected {occurrence} occurrence"))?;
                let (part, _, _) = crate::inspection::occurrence_definition(self, object, path)?;
                check[point] = crate::parameters::substitute(&c[point], self.parameters(part)?)
                    .with_context(|| format!("{point} on {path} ({part})"))?;
            }
        }
        let c = crate::parameters::substitute(&check, self.parameters(object)?)?;
        if metric == "rotary_clearance_mm" {
            return crate::rotary_clearance::report(p, self, &c);
        }
        if metric == "travel_clearance_mm" {
            return crate::travel_clearance::report(p, self, &c);
        }
        if metric == "workspace_clearance_mm" {
            return crate::travel_clearance::workspace_report(p, self, &c);
        }
        let mut report = json!({"id":name,"metric":metric,"ref":object});
        let shape = self.shape(object)?;
        let actual = match metric {
            "x_mm" | "y_mm" | "z_mm" => {
                let axis = usize::from(metric.as_bytes()[0] - b'x');
                let bounds = shape.bounds();
                bounds[axis + 3] - bounds[axis]
            }
            "volume_mm3" => shape.volume(),
            "area_mm2" => shape.0.iter().map(Solid::area).sum(),
            "solids" => shape.0.len() as f64,
            "interferences" => self
                .clashes(object)?
                .as_array()
                .context("Expected interference list")?
                .len() as f64,
            "clearance_mm" => {
                let geometry = crate::inspection::clearance(
                    self,
                    object,
                    c["first"].as_str().context("Expected first occurrence")?,
                    c["second"].as_str().context("Expected second occurrence")?,
                )?;
                let distance = geometry["distance_mm"]
                    .as_f64()
                    .context("Invalid clearance")?;
                report["first"] = c["first"].clone();
                report["second"] = c["second"].clone();
                report["geometry"] = geometry;
                distance
            }
            "axis_angle_deg" | "axis_offset_mm" => {
                let first = c["first"].as_str().context("Expected first occurrence")?;
                let second = c["second"].as_str().context("Expected second occurrence")?;
                let first_point = serde_json::from_value(c["first_point"].clone())
                    .context("Expected three coordinates for first_point")?;
                let second_point = serde_json::from_value(c["second_point"].clone())
                    .context("Expected three coordinates for second_point")?;
                let tolerance = c
                    .get("pick_tolerance_mm")
                    .map(|v| v.as_f64().context("Expected numeric pick_tolerance_mm"))
                    .transpose()?
                    .unwrap_or(crate::axes::DEFAULT_PICK_MM);
                let geometry = crate::axes::inspect(
                    self,
                    object,
                    (first, first_point),
                    (second, second_point),
                    tolerance,
                )?;
                let actual = geometry[metric]
                    .as_f64()
                    .context("Invalid measured axis relation")?;
                report["first"] = json!(first);
                report["second"] = json!(second);
                report["geometry"] = geometry;
                actual
            }
            "mass_kg" => crate::mass::properties(p, self, object)?["mass_kg"]
                .as_f64()
                .context("Invalid mass")?,
            "cylindrical_face_count" => {
                let d = c["diameter_mm"].as_f64().context("Expected diameter_mm")?;
                shape.0.iter().flat_map(|s| s.iter_face())
                    .filter_map(|face| face.surface())
                    .filter(|s| matches!(s.kind,cadrum::SurfaceKind::Cylinder {radius} if (2.*radius-d).abs()<1e-6))
                    .count() as f64
            }
            _ => bail!("Unknown check metric {metric}"),
        };
        report["actual"] = json!(actual);
        let number = |key: &str| {
            c.get(key)
                .map(|v| {
                    v.as_f64()
                        .with_context(|| format!("Expected numeric {key}"))
                })
                .transpose()
        };
        let minimum = number("minimum")?;
        let maximum = number("maximum")?;
        let pass = if minimum.is_some() || maximum.is_some() {
            ensure!(
                c.get("expected").is_none() && c.get("tolerance").is_none(),
                "Use either minimum/maximum or expected/tolerance"
            );
            ensure!(
                !matches!((minimum,maximum),(Some(lo),Some(hi)) if lo>hi),
                "minimum exceeds maximum"
            );
            if let Some(lo) = minimum {
                report["minimum"] = json!(lo);
            }
            if let Some(hi) = maximum {
                report["maximum"] = json!(hi);
            }
            minimum.is_none_or(|lo| actual >= lo) && maximum.is_none_or(|hi| actual <= hi)
        } else {
            let expected =
                number("expected")?.context("Expected numeric expected, minimum or maximum")?;
            let tol = number("tolerance")?.unwrap_or(1e-6);
            ensure!(tol >= 0., "Negative tolerance on {name}");
            report["expected"] = json!(expected);
            report["tolerance"] = json!(tol);
            (actual - expected).abs() <= tol
        };
        report["status"] = json!(if pass { "passed" } else { "failed" });
        Ok(report)
    }

    /// Evaluate a named requirement without enforcing the outcome. Invalid
    /// inputs still return an error; a geometric failure returns its evidence.
    pub fn check_report(&self, p: &Project, name: &str) -> Result<Value> {
        let c = p
            .checks
            .iter()
            .find(|c| c["id"] == name)
            .with_context(|| format!("Unknown check {name}"))?;
        self.evaluate_check(p, c)
            .with_context(|| format!("Check {name}"))
    }

    pub fn checks(&self, p: &Project) -> Result<Vec<Value>> {
        p.checks
            .iter()
            .map(|c| {
                let name = id(c)?;
                let report = self
                    .evaluate_check(p, c)
                    .with_context(|| format!("Check {name}"))?;
                match report["status"].as_str() {
                    Some("certified") => Ok(report),
                    Some("passed") if report.get("expected").is_some() => {
                        // Keep the existing successful scalar validation record.
                        Ok(json!({"id":name,"actual":report["actual"],"expected":report["expected"],
                            "tolerance":report["tolerance"]}))
                    }
                    Some("passed") => Ok(report),
                    _ => Err(CheckFailure(report).into()),
                }
            })
            .collect()
    }
}

pub fn apply(p: &mut Project, commands: &Value) -> Result<()> {
    let batch = commands.as_array().context("Expected a command array")?;
    ensure!(!batch.is_empty(), "Empty command batch");
    let mut candidate = p.clone();
    for (i, cmd) in batch.iter().enumerate() {
        edit(&mut candidate, cmd).with_context(|| format!("Batch command {}", i + 1))?;
    }
    *p = candidate;
    Ok(())
}
fn edit(p: &mut Project, cmd: &Value) -> Result<()> {
    let op = cmd["op"].as_str().context("Expected op")?;
    let fields =
        crate::design_tree::edit_fields(op).with_context(|| format!("Unknown edit {op}"))?;
    for field in cmd.as_object().context("Expected a command object")?.keys() {
        ensure!(
            field == "op" || fields.contains(field),
            "Unknown field {field} for {op}"
        );
    }
    match op {
        "configuration.put" | "configuration.remove" => {
            let name = cmd["name"]
                .as_str()
                .context("Expected configuration name")?;
            validate_id(name)?;
            if op == "configuration.put" {
                p.configurations.insert(
                    name.into(),
                    serde_json::from_value(cmd["configuration"].clone())?,
                );
            } else {
                p.configurations
                    .remove(name)
                    .with_context(|| format!("Unknown configuration {name}"))?;
            }
        }
        "material.put" | "material.remove" => {
            let key = cmd["name"].as_str().context("Expected material name")?;
            if op == "material.put" {
                p.materials
                    .insert(key.into(), serde_json::from_value(cmd["material"].clone())?);
            } else {
                p.materials.remove(key).context("Unknown material")?;
            }
        }
        "put" | "remove" => {
            let list = match cmd["kind"].as_str() {
                Some("part") => &mut p.parts,
                Some("assembly") => &mut p.assemblies,
                Some("drawing") => &mut p.drawings,
                Some("hole_setup") => &mut p.hole_setups,
                Some("check") => &mut p.checks,
                _ => bail!("Expected part, assembly, drawing, hole_setup or check"),
            };
            let key = if op == "put" {
                id(&cmd["item"])?
            } else {
                id(cmd)?
            };
            let i = list.iter().position(|item| item["id"] == key);
            if op == "remove" {
                list.remove(i.context("Cannot remove missing item")?);
            } else if let Some(i) = i {
                list[i] = cmd["item"].clone()
            } else {
                list.push(cmd["item"].clone())
            }
        }
        "parameter.set" | "parameter.define" | "parameter.remove" => {
            let key = cmd["name"].as_str().context("Expected parameter name")?;
            let scope = match (cmd.get("part"), cmd.get("assembly")) {
                (Some(id), None) => Some(
                    p.parts
                        .iter_mut()
                        .find(|v| v["id"] == *id)
                        .context("Unknown part id")?,
                ),
                (None, Some(id)) => Some(
                    p.assemblies
                        .iter_mut()
                        .find(|v| v["id"] == *id)
                        .context("Unknown assembly id")?,
                ),
                (None, None) => None,
                _ => bail!("Specify at most one parameter scope"),
            };
            let map = if let Some(scope) = scope {
                if scope.get("parameters").is_none() {
                    scope["parameters"] = json!({});
                }
                scope["parameters"]
                    .as_object_mut()
                    .context("Expected a parameter map")?
            } else {
                &mut p.parameters
            };
            if op == "parameter.remove" {
                map.remove(key).context("Unknown parameter")?;
            } else {
                ensure!(
                    map.contains_key(key) == (op == "parameter.set"),
                    "Parameter {key} {}",
                    if op == "parameter.set" {
                        "does not exist"
                    } else {
                        "already exists"
                    }
                );
                map.insert(
                    key.into(),
                    cmd.get("value").context("Expected value")?.clone(),
                );
            }
        }
        "feature.append" | "feature.insert" | "feature.replace" | "feature.remove" => {
            let part = p
                .parts
                .iter_mut()
                .find(|v| v["id"] == cmd["part"])
                .context("Unknown part id")?;
            let list = part["features"]
                .as_array_mut()
                .context("Expected features list")?;
            let feature = || {
                cmd.get("feature")
                    .filter(|f| f.is_object())
                    .cloned()
                    .context("Expected feature object")
            };
            if op == "feature.append" {
                list.push(feature()?);
            } else {
                let key = if op == "feature.insert" {
                    &cmd["before"]
                } else {
                    &cmd["id"]
                };
                let i = list
                    .iter()
                    .position(|f| f["id"] == *key)
                    .context("Unknown feature id")?;
                match op {
                    "feature.insert" => list.insert(i, feature()?),
                    "feature.replace" => list[i] = feature()?,
                    _ => {
                        list.remove(i);
                    }
                }
            }
        }
        _ => bail!("Unknown edit {op}"),
    }
    Ok(())
}
