//! Derive exploded geometry, item numbers and occurrence-anchored leaders for
//! an assembly sheet without modifying its functional model.
use crate::{
    kernel::Shape,
    project::{Model, Project},
};
use anyhow::{Context, Result, bail, ensure};
use cadrum::{DVec3 as Point3, Mesh};
use glam::{DMat4, DVec3};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Balloon {
    path: String,
    point: Option<[f64; 3]>,
    world_point: Option<[f64; 3]>,
    view: String,
    offset_mm: [f64; 2],
}

/// First two components give the orthographic drawing coordinates. The
/// third increases toward the observer.
fn coordinates(view: &str, point: Point3) -> Result<Point3> {
    Ok(match view {
        "top" => point,
        "front" => Point3::new(point.x, point.z, -point.y),
        "right" => Point3::new(point.y, point.z, point.x),
        _ => bail!("Unknown balloon view {view}"),
    })
}

fn visible(view: &str, point: Point3, mesh: &Mesh) -> Result<bool> {
    let target = coordinates(view, point)?;
    for triangle in mesh.indices.chunks_exact(3) {
        let a = coordinates(view, mesh.vertices[triangle[0]])?;
        let b = coordinates(view, mesh.vertices[triangle[1]])?;
        let c = coordinates(view, mesh.vertices[triangle[2]])?;
        let ab = (b - a).truncate();
        let ac = (c - a).truncate();
        let ap = (target - a).truncate();
        let area = ab.perp_dot(ac);
        if area.abs() < 1e-12 {
            continue;
        }
        let u = ap.perp_dot(ac) / area;
        let v = ab.perp_dot(ap) / area;
        if u >= -1e-10 && v >= -1e-10 && u + v <= 1. + 1e-10 {
            let depth = a.z + u * (b.z - a.z) + v * (c.z - a.z);
            // Curve tessellation has 0.025 mm chordal deflection.
            if depth - target.z > 0.03 {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// Exploded displacements are additive in drawing/world axes, including an
/// ancestor displacement when a leaf and its subassembly are both specified.
/// Prepare the resolved drawing specification returned by `project::resolve_drawing`.
pub fn prepare(project: &Project, model: &Model, spec: &Value) -> Result<(Shape, Value)> {
    let (shape, sheet, _) = presentation(project, model, spec)?;
    Ok((shape, sheet))
}

pub(crate) fn presentation(
    project: &Project,
    model: &Model,
    spec: &Value,
) -> Result<(Shape, Value, crate::exploded::Layout)> {
    let mut layout = crate::exploded::Layout::default();
    let target = spec["ref"].as_str().context("Missing drawing ref")?;
    let mut sheet = spec.clone();
    let table = spec.get("parts_list").map_or(Ok(false), |v| {
        v.as_bool().context("parts_list must be true or false")
    })?;
    let bubbles: Vec<Balloon> = spec
        .get("balloons")
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .context("Invalid drawing balloons")?
        .unwrap_or_default();
    let offsets: BTreeMap<String, [f64; 3]> = spec
        .get("exploded")
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .context("exploded must map occurrence paths to XYZ offsets")?
        .unwrap_or_default();
    if !table && offsets.is_empty() && bubbles.is_empty() {
        if let Some(obj) = sheet.as_object_mut() {
            obj.remove("parts_list");
        }
        return Ok((model.shape(target)?.clone(), sheet, layout));
    }
    let leaves = model.leaves(target)?;
    let order = crate::purchasing::Order::for_object(model, target)?;
    let mut rows = Vec::new();
    let mut items = BTreeMap::new();
    for (i, (&reference, quantity)) in order.quantities.iter().enumerate() {
        let (number, description) = if let Some(purchase) = model.purchases().get(reference) {
            (
                purchase.part_number.clone(),
                format!("{} / {}", purchase.manufacturer, purchase.description),
            )
        } else {
            let drawing = project.drawings.iter().find(|s| s["ref"] == reference);
            (
                crate::project::drawing_number(
                    drawing.and_then(|s| s.get("number")),
                    model.parameters(reference)?,
                    reference,
                )?,
                drawing
                    .and_then(|s| s["title"].as_str())
                    .unwrap_or(reference)
                    .to_owned(),
            )
        };
        let item = i + 1;
        items.insert(reference, item);
        rows.push(json!({"item":item,"ref":reference,"quantity":quantity,
            "number":number,"description":description}));
    }
    if table {
        sheet["parts_list"] = json!(rows)
    } else {
        sheet.as_object_mut().unwrap().remove("parts_list");
    }

    let mut used = BTreeSet::new();
    let mut poses = BTreeMap::new();
    let mut shapes = Vec::new();
    for leaf in leaves {
        let rigid = DMat4::from_cols_array(&leaf.transform).transpose();
        let mut offset = DVec3::ZERO;
        let mut path = Some(leaf.path.as_str());
        while let Some(prefix) = path {
            if let Some(v) = offsets.get(prefix) {
                offset += DVec3::from(*v);
                used.insert(prefix);
            }
            path = prefix.rsplit_once('/').map(|(parent, _)| parent);
        }
        let display = DMat4::from_translation(offset) * rigid;
        if offset != DVec3::ZERO {
            layout.offsets.insert(leaf.path.clone(), offset.to_array());
        }
        shapes.push(
            model
                .shape(&leaf.reference)?
                .transformed(display.transpose().to_cols_array())
                .map_err(anyhow::Error::msg)?,
        );
        poses.insert(
            leaf.path.as_str(),
            (leaf.reference.as_str(), rigid, display),
        );
    }
    for path in offsets.keys() {
        ensure!(
            used.contains(path.as_str()),
            "Exploded occurrence path does not exist: {path}"
        );
    }
    let shape = Shape::compound(&shapes).map_err(anyhow::Error::msg)?;
    if !bubbles.is_empty() {
        let mesh = shape.mesh().map_err(anyhow::Error::msg)?;
        let mut labels = Vec::new();
        for bubble in bubbles {
            let (reference, rigid, display) = poses
                .get(bubble.path.as_str())
                .with_context(|| format!("Unknown balloon leaf occurrence {}", bubble.path))?;
            let local = match (bubble.point, bubble.world_point) {
                (Some(p), None) => DVec3::from(p),
                (None, Some(p)) => rigid.inverse().transform_point3(DVec3::from(p)),
                _ => bail!(
                    "Balloon {} requires either point or world_point",
                    bubble.path
                ),
            };
            // Face::project respects trims, including inside bores.
            let query = Point3::from_array(local.to_array());
            let face_index = model
                .shape(reference)?
                .0
                .iter()
                .flat_map(|s| s.iter_face())
                .position(|face| face.project(query).0.distance(query) <= 1e-5)
                .with_context(|| format!("Balloon anchor misses a surface of {}", bubble.path))?;
            let placed = Point3::from_array(display.transform_point3(local).to_array());
            ensure!(
                visible(&bubble.view, placed, &mesh)?,
                "Balloon anchor {} is hidden in {} view",
                bubble.path,
                bubble.view
            );
            let anchor = coordinates(&bubble.view, placed)?.truncate().to_array();
            let ordered_ref = order.reference_at(&bubble.path)?;
            labels.push(json!({"item":items[ordered_ref],"view":bubble.view,"anchor":anchor,"offset_mm":bubble.offset_mm}));
            layout.balloons.push(crate::exploded::Balloon {
                item: items[ordered_ref],
                path: bubble.path,
                part: (*reference).to_owned(),
                reference: ordered_ref.to_owned(),
                face_index,
                installed_mm: rigid.transform_point3(local).to_array(),
                offset_mm: bubble.offset_mm,
            });
        }
        sheet["balloons"] = json!(labels);
    }
    Ok((shape, sheet, layout))
}
