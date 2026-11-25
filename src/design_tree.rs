//! Inspect the rebuilt design and trace changes through definition references.

use crate::{
    parts,
    project::{Model, Project, evaluated_spec, id},
};
use anyhow::{Context, Result, ensure};
use glam::DMat4;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

#[derive(Deserialize)]
struct Operation {
    inputs: Vec<String>,
    example: Value,
    context: Option<String>,
}

#[derive(Deserialize)]
struct Authoring {
    format: String,
    example_project: Value,
    part_metadata: Value,
    feature_contexts: Value,
    edits: BTreeMap<String, Operation>,
    features: BTreeMap<String, Operation>,
}

static AUTHORING: LazyLock<Authoring> = LazyLock::new(|| {
    serde_json::from_str(include_str!("design_tree/catalog.json"))
        .expect("embedded operation catalog")
});

pub(crate) fn edit_fields(op: &str) -> Option<&'static [String]> {
    Some(&AUTHORING.edits.get(op)?.inputs)
}
pub(crate) fn feature_fields(op: &str) -> Option<&'static [String]> {
    Some(&AUTHORING.features.get(op)?.inputs)
}

fn operations(table: &BTreeMap<String, Operation>, common: &[&str]) -> Value {
    let mut out = json!({});
    for (name, operation) in table {
        let inputs: Vec<_> = common
            .iter()
            .copied()
            .chain(operation.inputs.iter().map(String::as_str))
            .collect();
        let mut example = operation.example.clone();
        example["op"] = json!(name);
        let mut entry = json!({"inputs":inputs,"example":example});
        if let Some(context) = &operation.context {
            entry["context"] = json!(context);
        }
        out[name] = entry;
    }
    out
}

/// The parser uses the same operation names and input allowlists as this report.
pub fn catalog() -> Value {
    json!({
        "format":AUTHORING.format,
        "example_project":AUTHORING.example_project,
        "part_metadata":AUTHORING.part_metadata,
        "assembly_metadata":{"purchase":AUTHORING.part_metadata["purchase"]},
        "feature_contexts":AUTHORING.feature_contexts,
        "edits":operations(&AUTHORING.edits, &["op"]),
        "features":operations(&AUTHORING.features, &["id","op"])
    })
}

struct Definition<'a> {
    spec: &'a Value,
    assembly: bool,
    dependencies: BTreeSet<&'a str>,
}

/// Top-level designs that can be opened individually in a manufacturing package.
pub fn roots(p: &Project) -> Result<Vec<&str>> {
    let definitions = definitions(p)?;
    Ok(root_ids(&definitions))
}

fn root_ids<'a>(definitions: &BTreeMap<&'a str, Definition<'a>>) -> Vec<&'a str> {
    let inputs: BTreeSet<_> = definitions
        .values()
        .flat_map(|d| d.dependencies.iter().copied())
        .collect();
    definitions
        .keys()
        .copied()
        .filter(|id| !inputs.contains(id))
        .collect()
}

/// Definitions used only behind a purchased assembly boundary retain their models
/// while fabrication schedules and flattened purchasing lists omit their internals.
pub fn vendor_internal_definitions<'a>(p: &'a Project, model: &Model) -> Result<BTreeSet<&'a str>> {
    vendor_internals(p, |name| model.purchases().contains_key(name))
}

pub(crate) fn vendor_internals(
    p: &Project,
    purchased: impl Fn(&str) -> bool,
) -> Result<BTreeSet<&str>> {
    if !p.assemblies.iter().any(|s| s.get("purchase").is_some()) {
        return Ok(BTreeSet::new());
    }
    let definitions = definitions(p)?;
    let mut internal: BTreeSet<_> = definitions.keys().copied().collect();
    let mut pending = root_ids(&definitions);
    while let Some(id) = pending.pop() {
        let definition = &definitions[id];
        if internal.remove(id) && !(definition.assembly && purchased(id)) {
            pending.extend(&definition.dependencies);
        }
    }
    Ok(internal)
}

fn definitions(p: &Project) -> Result<BTreeMap<&str, Definition<'_>>> {
    let mut definitions = BTreeMap::new();
    for part in &p.parts {
        definitions.insert(
            id(part)?,
            Definition {
                spec: part,
                assembly: false,
                dependencies: parts::references(part)?,
            },
        );
    }
    for assembly in &p.assemblies {
        let dependencies = assembly["instances"]
            .as_array()
            .context("Expected assembly instances")?
            .iter()
            .map(|i| i["ref"].as_str().context("Expected instance ref"))
            .collect::<Result<_>>()?;
        definitions.insert(
            id(assembly)?,
            Definition {
                spec: assembly,
                assembly: true,
                dependencies,
            },
        );
    }
    Ok(definitions)
}

fn downstream<'a>(
    name: &'a str,
    parents: &BTreeMap<&'a str, BTreeSet<&'a str>>,
) -> BTreeSet<&'a str> {
    let mut objects = BTreeSet::new();
    let mut pending = vec![name];
    while let Some(current) = pending.pop() {
        for parent in parents.get(current).into_iter().flatten() {
            if objects.insert(*parent) {
                pending.push(parent);
            }
        }
    }
    objects
}

fn affected<'a>(
    items: &'a [Value],
    name: &str,
    downstream: &BTreeSet<&str>,
) -> Result<BTreeSet<&'a str>> {
    let mut affected = BTreeSet::new();
    for item in items {
        let reference = item["ref"]
            .as_str()
            .context("Expected drawing or check ref")?;
        if reference == name || downstream.contains(reference) {
            affected.insert(id(item)?);
        }
    }
    Ok(affected)
}

/// Map an authored shop sheet to the sheets that cite its configured mark.
fn drawing_citations(p: &Project) -> Result<BTreeMap<&str, BTreeSet<&str>>> {
    let mut citations: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for drawing in &p.drawings {
        let author = id(drawing)?;
        let notes = drawing["notes"].as_array().into_iter().flatten();
        let leaders = drawing["callouts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| c.get("text"));
        let fields = ["title", "material", "finish", "tolerance"]
            .into_iter()
            .filter_map(|k| drawing.get(k));
        for fragments in notes
            .chain(leaders)
            .chain(fields)
            .filter_map(Value::as_array)
        {
            for target in fragments
                .iter()
                .filter_map(|f| f["drawing_number"].as_str())
            {
                citations.entry(target).or_default().insert(author);
            }
        }
    }
    Ok(citations)
}

fn occurrences(model: &Model, root: &str) -> Result<Vec<Value>> {
    let mut rows = Vec::new();
    let mut pending = Vec::new();
    for child in model.children(root)?.iter().rev() {
        pending.push((child.path.clone(), child, DMat4::IDENTITY));
    }
    while let Some((path, child, parent_transform)) = pending.pop() {
        let transform = parent_transform * DMat4::from_cols_array(&child.transform).transpose();
        let children = model.children(&child.reference)?;
        rows.push(json!({
            "path": path, "ref":child.reference, "kind":if children.is_empty() {"part"} else {"assembly"},
            "world_transform":transform.transpose().to_cols_array()
        }));
        for nested in children.iter().rev() {
            pending.push((format!("{path}/{}", nested.path), nested, transform));
        }
    }
    Ok(rows)
}

fn feature_history(spec: &Value) -> Vec<Value> {
    let mut history = Vec::new();
    let mut previous = None;
    for (index, feature) in spec["features"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let mut row = json!({"order":index+1, "id":feature["id"], "op":feature["op"]});
        if let Some(previous) = previous {
            row["previous_feature"] = previous;
        }
        if let Some(source) = feature.get("source") {
            row["source_feature"] = source.clone();
        }
        if let Some(reference) = feature.get("ref") {
            row["source_part"] = reference.clone();
        }
        history.push(row);
        previous = Some(feature["id"].clone());
    }
    history
}

/// Report direct build inputs, rebuild consumers, and geometry as placed at this revision.
pub fn tree(p: &Project, model: &Model, selected: Option<&str>) -> Result<Value> {
    let definitions = definitions(p)?;
    if let Some(name) = selected {
        ensure!(definitions.contains_key(name), "Unknown object {name}");
    }
    let mut parents: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for (&name, definition) in &definitions {
        for &reference in &definition.dependencies {
            parents.entry(reference).or_default().insert(name);
        }
    }
    let roots: Vec<_> = definitions
        .keys()
        .filter(|name| !parents.contains_key(**name))
        .collect();
    let globals = crate::parameters::resolve(&Default::default(), Some(&json!(p.parameters)))?;
    let citations = drawing_citations(p)?;
    let mut objects = json!({});
    for (&name, def) in &definitions {
        if selected.is_some_and(|id| id != name) {
            continue;
        }
        let spec = evaluated_spec(p, def.spec)?;
        let consumers = downstream(name, &parents);
        let sheets = affected(&p.drawings, name, &consumers)?;
        let citing_sheets = sheets
            .iter()
            .filter_map(|s| citations.get(s))
            .flatten()
            .copied();
        let impacted_sheets: BTreeSet<_> = sheets.iter().copied().chain(citing_sheets).collect();
        let mut row = json!({
            "kind":if def.assembly {"assembly"} else {"part"},
            "parameters":spec["parameters"],
            "parameter_definitions":def.spec.get("parameters").cloned().unwrap_or_else(||json!({})),
            "datums":model.datums(name)?.as_object().cloned().unwrap_or_default(),
            "dependencies":def.dependencies, "used_by":parents.get(name).cloned().unwrap_or_default(),
            "impact":{"objects":consumers, "drawings":impacted_sheets, "checks":affected(&p.checks,name,&consumers)?}
        });
        let selections = model.datum_selections(name)?;
        if selections.as_object().is_some_and(|s| !s.is_empty()) {
            row["datum_selections"] = selections.clone();
        }
        for field in ["step_product_name", "step_import", "purchase"] {
            if let Some(value) = spec.get(field) {
                row[field] = value.clone();
            }
        }
        if def.assembly {
            let items = occurrences(model, name)?;
            row["occurrence_count"] = json!(items.len());
            row["leaf_count"] = json!(model.leaves(name)?.len());
            row["occurrences"] = Value::Array(items);
            row["bom"] = model.bom(name)?;
        } else {
            row["features"] = Value::Array(feature_history(&spec));
            for field in ["material_id", "source"] {
                if let Some(value) = spec.get(field) {
                    row[field] = value.clone();
                }
            }
        }
        objects[name] = row;
    }
    let mut report = json!({"format":"cadex-tree/1", "units":p.units, "roots":roots, "parameters":globals,
              "parameter_definitions":p.parameters, "objects":objects, "drawing_number_used_by":citations});
    if !p.configurations.is_empty() {
        report["configurations"] = serde_json::to_value(&p.configurations)?;
    }
    Ok(report)
}
