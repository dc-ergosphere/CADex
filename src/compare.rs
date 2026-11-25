//! Rebuild two snapshots and compare stable design identities and their outputs.
use crate::{
    drawings,
    kernel::Shape,
    project::{Model, Project},
};
use anyhow::{Context, Result, ensure};
use cadrum::Solid;
use glam::{DMat4, DQuat, DVec3};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

const LENGTH_MM: f64 = 1e-6;
const ANGLE_DEG: f64 = 1e-7;
const MEASURE_ABS: f64 = 1e-6;
const MEASURE_REL: f64 = 1e-9;

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

struct Definition<'a> {
    kind: &'static str,
    source: &'a Value,
}

struct Revision<'a> {
    project: &'a Project,
    model: Model,
    definitions: BTreeMap<String, Definition<'a>>,
    globals: Value,
    roots: BTreeSet<&'a str>,
}

impl<'a> Revision<'a> {
    fn new(project: &'a Project) -> Result<Self> {
        let model = Model::build(project)?;
        let mut definitions = BTreeMap::new();
        for (kind, items) in [("part", &project.parts), ("assembly", &project.assemblies)] {
            for item in items {
                definitions.insert(
                    crate::project::id(item)?.to_owned(),
                    Definition { kind, source: item },
                );
            }
        }
        let globals = crate::parameters::resolve(
            &Map::new(),
            Some(&Value::Object(project.parameters.clone())),
        )?;
        Ok(Self {
            project,
            model,
            definitions,
            globals,
            roots: crate::design_tree::roots(project)?.into_iter().collect(),
        })
    }

    fn scope(&self, selected: Option<&str>) -> Result<BTreeSet<String>> {
        let Some(id) = selected else {
            return Ok(self.definitions.keys().cloned().collect());
        };
        let mut result = BTreeSet::new();
        let mut pending = vec![id];
        while let Some(id) = pending.pop() {
            let Some(d) = self.definitions.get(id) else {
                continue;
            };
            if !result.insert(id.to_owned()) {
                continue;
            }
            if d.kind == "assembly" {
                pending.extend(
                    self.model
                        .children(id)?
                        .iter()
                        .map(|o| o.reference.as_str()),
                );
            } else {
                pending.extend(crate::parts::references(d.source)?);
            }
        }
        Ok(result)
    }
}

fn keys<'a>(a: &'a Value, b: &'a Value) -> BTreeSet<&'a str> {
    [a, b]
        .into_iter()
        .filter_map(Value::as_object)
        .flat_map(|map| map.keys().map(String::as_str))
        .collect()
}

fn fields<'a>(a: &'a Value, b: &'a Value) -> Vec<&'a str> {
    keys(a, b)
        .into_iter()
        .filter(|k| a.get(*k) != b.get(*k))
        .collect()
}

/// Feature order can change solid operations. Instance identity and placement
/// are independent of declaration order. Report both the IDs and any edits.
fn named_edits(a: &Value, b: &Value) -> Option<Value> {
    fn indexed(v: &Value) -> Option<(Vec<&str>, BTreeMap<&str, &Value>)> {
        let mut order = Vec::new();
        let mut entries = BTreeMap::new();
        for item in v.as_array()? {
            let id = item.get("id")?.as_str()?;
            if entries.insert(id, item).is_some() {
                return None;
            }
            order.push(id);
        }
        Some((order, entries))
    }
    let (old_order, old) = indexed(a)?;
    let (new_order, new) = indexed(b)?;
    let mut changes = Map::new();
    for &id in old.keys().chain(new.keys()).collect::<BTreeSet<_>>() {
        let row = match (old.get(id), new.get(id)) {
            (Some(l), Some(r)) if l != r => json!({"change":"changed","fields":fields(l,r)}),
            (None, Some(_)) => json!({"change":"added"}),
            (Some(_), None) => json!({"change":"removed"}),
            _ => continue,
        };
        changes.insert(id.to_owned(), row);
    }
    let mut report = json!({"by_id":changes});
    if old_order != new_order {
        report["order"] = json!({"before":old_order,"after":new_order});
    }
    Some(report)
}

fn parameters(a: &Value, b: &Value, av: &Value, bv: &Value) -> Value {
    let mut changes = Map::new();
    for key in keys(a, b) {
        let old = a
            .get(key)
            .map(|spec| json!({"source":spec,"value":av[key]}));
        let new = b
            .get(key)
            .map(|spec| json!({"source":spec,"value":bv[key]}));
        if old != new {
            changes.insert(key.into(), json!({"before":old,"after":new}));
        }
    }
    Value::Object(changes)
}

fn tolerance(a: f64, b: f64) -> f64 {
    MEASURE_ABS + MEASURE_REL * a.abs().max(b.abs())
}

struct Measures {
    bounds: [f64; 6],
    volume: f64,
    area: f64,
    solids: usize,
}

impl Measures {
    fn of(shape: &Shape) -> Self {
        Self {
            bounds: shape.bounds(),
            volume: shape.volume(),
            area: shape.0.iter().map(Solid::area).sum(),
            solids: shape.0.len(),
        }
    }
    fn json(&self) -> Value {
        let b = self.bounds;
        json!({"bounds_mm":b,"size_mm":[b[3]-b[0],b[4]-b[1],b[5]-b[2]],
            "volume_mm3":self.volume,"area_mm2":self.area,"solids":self.solids})
    }
}

fn brep(shape: &Shape) -> Result<String> {
    let mut bytes = Vec::new();
    Solid::write_brep(&shape.0, &mut bytes)?;
    Ok(hash(&bytes))
}

fn geometry(a: &Shape, b: &Shape, include_match: bool) -> Result<Option<Value>> {
    let (old, new) = (brep(a)?, brep(b)?);
    if old == new {
        return Ok(
            include_match.then(|| json!({"evidence":"same_brep_encoding","brep_sha256":old}))
        );
    }
    let (am, bm) = (Measures::of(a), Measures::of(b));
    let mut changed = Vec::new();
    if am
        .bounds
        .iter()
        .zip(bm.bounds)
        .any(|(l, r)| (l - r).abs() > LENGTH_MM)
    {
        changed.push("bounds_mm");
    }
    if (am.volume - bm.volume).abs() > tolerance(am.volume, bm.volume) {
        changed.push("volume_mm3");
    }
    if (am.area - bm.area).abs() > tolerance(am.area, bm.area) {
        changed.push("area_mm2");
    }
    let mut report = json!({"before":am.json(),"after":bm.json(),"brep_sha256":{"before":old,"after":new},
        "changed_measurements":changed});
    if !changed.is_empty() {
        report["evidence"] = json!("different_measurements");
        return Ok(Some(report));
    }
    // Envelopes and total volume cannot detect relocating a through-hole.
    // Compare occupied material in the common definition coordinate frame.
    let tol = tolerance(am.volume, bm.volume);
    match a.common_volume(b) {
        Ok(common)
            if common.is_finite() && common >= 0. && common <= am.volume.min(bm.volume) + tol =>
        {
            let removed = (am.volume - common).max(0.);
            let added = (bm.volume - common).max(0.);
            report["removed_material_mm3"] = json!(removed);
            report["added_material_mm3"] = json!(added);
            report["volume_tolerance_mm3"] = json!(tol);
            report["evidence"] = json!(if removed > tol || added > tol {
                "different_material"
            } else {
                "different_encoding_within_volume_tolerance"
            });
        }
        result => {
            report["evidence"] = json!("inconclusive_material_comparison");
            report["diagnostic"] = json!(match result {
                Ok(v) => format!("Intersection volume {v} mm³ is inconsistent with part volumes"),
                Err(e) => e,
            });
        }
    }
    Ok(Some(report))
}

fn definition(before: &Revision, after: &Revision, id: &str) -> Result<Option<Value>> {
    let a = before.definitions.get(id);
    let b = after.definitions.get(id);
    let mut row = Map::new();
    let (old, new) = (
        a.map(|d| d.source).unwrap_or(&Value::Null),
        b.map(|d| d.source).unwrap_or(&Value::Null),
    );
    let values = parameters(
        &old["parameters"],
        &new["parameters"],
        if a.is_some() {
            before.model.parameters(id)?
        } else {
            &Value::Null
        },
        if b.is_some() {
            after.model.parameters(id)?
        } else {
            &Value::Null
        },
    );
    if values != json!({}) {
        row.insert("parameters".into(), values);
    }
    match (a, b) {
        (Some(a), Some(b)) => {
            let source = fields(old, new);
            if !source.is_empty() {
                row.insert("source_fields".into(), json!(source));
            }
            for key in ["features", "instances"] {
                if old[key] != new[key]
                    && let Some(delta) = named_edits(&old[key], &new[key])
                {
                    row.insert(key.into(), delta);
                }
            }
            if a.kind != b.kind {
                row.insert("kind".into(), json!({"before":a.kind,"after":b.kind}));
            } else if a.kind == "part" {
                if let Some(evidence) = geometry(
                    before.model.shape(id)?,
                    after.model.shape(id)?,
                    !row.is_empty(),
                )? {
                    row.insert("geometry".into(), evidence);
                }
            }
            if row.is_empty() {
                return Ok(None);
            }
            row.entry("kind").or_insert(json!(b.kind));
            row.insert("change".into(), json!("changed"));
        }
        (Some(d), None) | (None, Some(d)) => {
            let added = a.is_none();
            row.insert("kind".into(), json!(d.kind));
            row.insert(
                "change".into(),
                json!(if added { "added" } else { "removed" }),
            );
            if d.kind == "part" {
                let snapshot = if added { after } else { before };
                row.insert(
                    "measurements".into(),
                    Measures::of(snapshot.model.shape(id)?).json(),
                );
            }
        }
        (None, None) => return Ok(None),
    }
    Ok(Some(Value::Object(row)))
}

struct Placed<'a> {
    reference: &'a str,
    matrix: DMat4,
    selected: bool,
}

fn placements<'a>(
    revision: &'a Revision,
    id: &str,
    selected: Option<&str>,
) -> Result<BTreeMap<String, Placed<'a>>> {
    let mut result = BTreeMap::new();
    if !revision.roots.contains(id) {
        return Ok(result);
    }
    let mut pending = vec![(
        String::new(),
        id,
        DMat4::IDENTITY,
        selected.is_none_or(|x| x == id),
    )];
    while let Some((parent, reference, frame, in_scope)) = pending.pop() {
        for child in revision.model.children(reference)? {
            let path = if parent.is_empty() {
                child.path.clone()
            } else {
                format!("{parent}/{}", child.path)
            };
            let matrix = frame * DMat4::from_cols_array(&child.transform).transpose();
            let keep = in_scope || selected == Some(&child.reference);
            result.insert(
                path.clone(),
                Placed {
                    reference: &child.reference,
                    matrix,
                    selected: keep,
                },
            );
            pending.push((path, &child.reference, matrix, keep));
        }
    }
    Ok(result)
}

fn pose(p: &Placed) -> Value {
    json!({"ref":p.reference,"transform":p.matrix.transpose().to_cols_array()})
}

fn occurrences(a: &Revision, b: &Revision, root: &str, selected: Option<&str>) -> Result<Value> {
    let (left, right) = (
        placements(a, root, selected)?,
        placements(b, root, selected)?,
    );
    let paths: BTreeSet<_> = left.keys().chain(right.keys()).collect();
    let mut changed = Map::new();
    for path in paths {
        if ![left.get(path), right.get(path)]
            .into_iter()
            .flatten()
            .any(|p| p.selected)
        {
            continue;
        }
        let row = match (left.get(path), right.get(path)) {
            (Some(l), Some(r)) => {
                let delta = (r.matrix.w_axis - l.matrix.w_axis).truncate();
                let turn = DQuat::from_mat4(&r.matrix) * DQuat::from_mat4(&l.matrix).conjugate();
                let angle = 2.
                    * DVec3::new(turn.x, turn.y, turn.z)
                        .length()
                        .atan2(turn.w.abs())
                        .to_degrees();
                if l.reference == r.reference && delta.length() <= LENGTH_MM && angle <= ANGLE_DEG {
                    continue;
                }
                json!({"change":if l.reference==r.reference{"moved"}else{"replaced"},
                    "before":pose(l),"after":pose(r),"translation_delta_mm":delta.to_array(),"rotation_delta_deg":angle})
            }
            (Some(l), None) => json!({"change":"removed","before":pose(l)}),
            (None, Some(r)) => json!({"change":"added","after":pose(r)}),
            _ => unreachable!(),
        };
        changed.insert(path.clone(), row);
    }
    Ok(Value::Object(changed))
}

fn bom(rev: &Revision, id: &str) -> Result<Value> {
    if !rev
        .definitions
        .get(id)
        .is_some_and(|d| d.kind == "assembly")
        && !rev.model.purchases().contains_key(id)
    {
        return Ok(json!({}));
    }
    let rows = rev.model.bom(id)?;
    let mut by_ref = Map::new();
    for row in rows.as_array().context("Expected BOM rows")? {
        by_ref.insert(
            row["ref"]
                .as_str()
                .context("Expected BOM reference")?
                .into(),
            row.clone(),
        );
    }
    Ok(Value::Object(by_ref))
}

fn changed_rows(a: &Value, b: &Value) -> Value {
    let mut rows = Map::new();
    for key in fields(a, b) {
        rows.insert(key.into(), json!({"before":a.get(key),"after":b.get(key)}));
    }
    Value::Object(rows)
}

fn focus(rev: &Revision, id: &str) -> Result<Value> {
    let Some(def) = rev.definitions.get(id) else {
        return Ok(Value::Null);
    };
    let shape = rev.model.shape(id)?;
    let mut summary = json!({"kind":def.kind,"measurements":Measures::of(shape).json()});
    if def.kind == "part" {
        summary["brep_sha256"] = json!(brep(shape)?);
    }
    if let Some(item) = rev.model.purchases().get(id) {
        summary["purchase"] = json!(item);
    }
    Ok(summary)
}

fn by_subject<'a>(rows: &'a [Value], scope: &BTreeSet<String>) -> BTreeMap<&'a str, &'a Value> {
    rows.iter()
        .filter(|s| s["ref"].as_str().is_some_and(|r| scope.contains(r)))
        .map(|s| (s["id"].as_str().expect("model validated ids"), s))
        .collect()
}

fn svg(rev: &Revision, drawing: &Value) -> Value {
    match drawings::project_sheet(rev.project, &rev.model, drawing) {
        Ok(sheet) => json!({"ref":drawing["ref"],"svg_sha256":hash(sheet.svg_bytes())}),
        Err(e) => json!({"ref":drawing["ref"],"render_error":format!("{e:#}")}),
    }
}

fn sheets(a: &Revision, b: &Revision, scope: &BTreeSet<String>) -> Value {
    let (left, right) = (
        by_subject(&a.project.drawings, scope),
        by_subject(&b.project.drawings, scope),
    );
    let ids: BTreeSet<_> = left.keys().chain(right.keys()).copied().collect();
    let mut changed = Map::new();
    for id in ids {
        let (l, r) = (left.get(id), right.get(id));
        let old = l.map(|s| svg(a, s));
        let new = r.map(|s| svg(b, s));
        let failed = [old.as_ref(), new.as_ref()]
            .into_iter()
            .flatten()
            .any(|s| s.get("render_error").is_some());
        if l == r && old == new && !failed {
            continue;
        }
        let status = match (l, r) {
            (None, _) => "added",
            (_, None) => "removed",
            _ if failed => "inconclusive",
            _ if old.as_ref().and_then(|s| s.get("svg_sha256"))
                != new.as_ref().and_then(|s| s.get("svg_sha256")) =>
            {
                "render_changed"
            }
            _ => "source_changed",
        };
        changed.insert(id.into(),json!({"change":status,"before":old,"after":new,
            "source_fields":fields(l.copied().unwrap_or(&Value::Null),r.copied().unwrap_or(&Value::Null))}));
    }
    Value::Object(changed)
}

pub fn report(before: &[u8], after: &[u8], object: Option<&str>) -> Result<Value> {
    let before_hash = hash(before);
    let after_hash = hash(after);
    let left = crate::json_io::project(before).context("Parsing before project")?;
    let right = crate::json_io::project(after).context("Parsing after project")?;
    let a = Revision::new(&left).context("Rebuilding before project")?;
    let b = Revision::new(&right).context("Rebuilding after project")?;
    let mut scope = a.scope(object)?;
    scope.extend(b.scope(object)?);
    if let Some(id) = object {
        ensure!(scope.contains(id), "Unknown object {id} in both revisions");
    }
    let mut definitions = Map::new();
    let mut placed = Map::new();
    let mut bills = Map::new();
    for id in &scope {
        if let Some(row) =
            definition(&a, &b, id).with_context(|| format!("Comparing definition {id}"))?
        {
            definitions.insert(id.clone(), row);
        }
        let changes = changed_rows(&bom(&a, id)?, &bom(&b, id)?);
        if changes != json!({}) {
            bills.insert(id.clone(), changes);
        }
    }
    for &root in a.roots.union(&b.roots) {
        let rows = occurrences(&a, &b, root, object)?;
        if rows != json!({}) {
            placed.insert(root.to_owned(), rows);
        }
    }
    let checks_a = serde_json::to_value(by_subject(&left.checks, &scope))?;
    let checks_b = serde_json::to_value(by_subject(&right.checks, &scope))?;
    let material_changes = changed_rows(
        &serde_json::to_value(&left.materials)?,
        &serde_json::to_value(&right.materials)?,
    );
    // Record focused B-rep evidence before rendering can attach a display triangulation.
    let focus = object
        .map(|id| -> Result<_> { Ok(json!({"before":focus(&a,id)?,"after":focus(&b,id)?})) })
        .transpose()?;
    let drawings = sheets(&a, &b, &scope);
    let mut result = json!({"format":"cadex-compare/1","before_revision":before_hash,"after_revision":after_hash,
        "object":object,"definitions_examined":scope.len(),"definitions":definitions,
        "project_parameters":parameters(&Value::Object(left.parameters.clone()),&Value::Object(right.parameters.clone()),&a.globals,&b.globals),
        "materials":material_changes,"occurrences":placed,"bom":bills,"drawings":drawings,
        "checks":changed_rows(&checks_a,&checks_b),
        "tolerances":{"length_mm":LENGTH_MM,"rotation_deg":ANGLE_DEG,"area_abs_mm2":MEASURE_ABS,
        "volume_abs_mm3":MEASURE_ABS,"area_volume_relative":MEASURE_REL}});
    if let Some(summary) = focus {
        result["focus"] = summary;
    }
    Ok(result)
}
