//! Drawing witnesses in installed model coordinates. Ordinary orthographic
//! witnesses lie on the subject's viewer-facing bounding plane. Section
//! witnesses lie on the specified cutting plane. Neither asserts face contact.
use crate::{
    assembly_sheet, drawings,
    project::{self, Model, Project},
};
use anyhow::{Result, bail};
use glam::{DMat4, DVec3};
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, hash_map::Entry};

type Point = [f64; 3];

#[derive(PartialEq)]
pub(crate) struct LocalDimension {
    pub kind: &'static str,
    pub value: f64,
    pub label: String,
    pub view: &'static str,
    pub projection: &'static str,
    pub plane: &'static str,
    pub origin: Point,
    pub normal: Point,
    pub anchors: Vec<Point>,
    pub lines: Vec<Vec<Point>>,
    pub label_point: Point,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dimension {
    pub id: String,
    pub kind: &'static str,
    pub label: String,
    pub value: f64,
    pub unit: &'static str,
    pub occurrence: String,
    pub owners: Vec<String>,
    pub subject: String,
    pub drawing: String,
    pub view: &'static str,
    pub projection: &'static str,
    pub plane: &'static str,
    pub plane_origin: Point,
    pub plane_normal: Point,
    pub anchors: Vec<Point>,
    pub lines: Vec<Vec<Point>>,
    pub label_point: Point,
}

impl LocalDimension {
    fn place(
        &self,
        drawing: &str,
        index: usize,
        subject: &str,
        path: &str,
        owners: &[String],
        pose: DMat4,
    ) -> Dimension {
        let position = |xyz: &Point| pose.transform_point3(DVec3::from_array(*xyz)).to_array();
        Dimension {
            id: format!("{drawing}/{}/{index}/{path}", self.kind),
            kind: self.kind,
            label: self.label.clone(),
            value: self.value,
            unit: if self.kind == "angular" { "deg" } else { "mm" },
            occurrence: path.into(),
            owners: owners.into(),
            subject: subject.into(),
            drawing: drawing.into(),
            view: self.view,
            projection: self.projection,
            plane: self.plane,
            plane_origin: position(&self.origin),
            plane_normal: pose
                .transform_vector3(DVec3::from_array(self.normal))
                .to_array(),
            anchors: self.anchors.iter().map(position).collect(),
            lines: self
                .lines
                .iter()
                .map(|p| p.iter().map(position).collect())
                .collect(),
            label_point: position(&self.label_point),
        }
    }
}

fn applicable(spec: &Value) -> bool {
    if spec["exploded"]
        .as_object()
        .is_some_and(|offsets| !offsets.is_empty())
    {
        return false;
    }
    ["dimensions", "radial_dimensions", "angular_dimensions"]
        .iter()
        .any(|&key| {
            spec.get(key)
                .is_some_and(|v| v.as_array().is_none_or(|a| !a.is_empty()))
        })
        || spec["callouts"].as_array().is_some_and(|a| {
            a.iter()
                .any(|v| v.get("bore_center").is_some() && v.get("thread").is_none())
        })
}

#[derive(Serialize)]
pub struct DimensionWarning {
    pub drawing: String,
    pub subject: String,
    pub message: String,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DimensionReport {
    pub dimensions: Vec<Dimension>,
    pub dimension_warnings: Vec<DimensionWarning>,
}

fn prepare_sheet(project: &Project, model: &Model, sheet: &Value) -> Result<Vec<LocalDimension>> {
    project::id(sheet)?;
    let resolved = crate::drawings::resolved_spec(project, model, sheet)?;
    let (shape, spec) = assembly_sheet::prepare(project, model, &resolved)?;
    drawings::model_dimensions(&shape, &spec).map_err(anyhow::Error::msg)
}

/// Collect dimensions of this object and its installed occurrences. A damaged
/// drawing is reported once and leaves the solid and other sheets viewable.
pub fn report(project: &Project, model: &Model, object: &str) -> Result<DimensionReport> {
    model.shape(object)?;
    let mut drawings_by_subject = HashMap::<&str, Vec<(usize, &Value)>>::new();
    for (index, sheet) in project
        .drawings
        .iter()
        .enumerate()
        .filter(|(_, s)| applicable(s))
    {
        if let Some(target) = sheet["ref"].as_str() {
            drawings_by_subject
                .entry(target)
                .or_default()
                .push((index, sheet));
        }
    }
    let mut result = DimensionReport::default();
    if drawings_by_subject.is_empty() {
        return Ok(result);
    }
    let assembly = !model.children(object)?.is_empty();
    let root_path = if assembly {
        String::new()
    } else {
        object.to_owned()
    };
    let mut todo = vec![(object, root_path, DMat4::IDENTITY)];
    let mut measured = HashMap::<usize, Vec<LocalDimension>>::new();
    while let Some((subject, path, pose)) = todo.pop() {
        if let Some(sheets) = drawings_by_subject.get(subject) {
            let owners = match model.leaves(subject) {
                Ok(leaves) => leaves
                    .iter()
                    .map(|leaf| join_path(&path, &leaf.path))
                    .collect(),
                Err(_) => vec![path.clone()],
            };
            for &(index, sheet) in sheets {
                let id = sheet["id"].as_str().unwrap_or("(unnamed drawing)");
                let values = match measured.entry(index) {
                    Entry::Occupied(e) => e.into_mut(),
                    Entry::Vacant(e) => e.insert(match prepare_sheet(project, model, sheet) {
                        Ok(values) => values,
                        Err(error) => {
                            result.dimension_warnings.push(DimensionWarning {
                                drawing: id.into(),
                                subject: subject.into(),
                                message: format!("{error:#}"),
                            });
                            vec![]
                        }
                    }),
                };
                result.dimensions.extend(
                    values
                        .iter()
                        .enumerate()
                        .map(|(i, d)| d.place(id, i + 1, subject, &path, &owners, pose)),
                );
            }
        }
        for child in model.children(subject)?.iter().rev() {
            let child_pose = DMat4::from_cols_array(&child.transform).transpose();
            todo.push((
                &child.reference,
                join_path(&path, &child.path),
                pose * child_pose,
            ));
        }
    }
    Ok(result)
}

/// Strict collection for callers that require every selected sheet to resolve.
pub fn collect(project: &Project, model: &Model, object: &str) -> Result<Vec<Dimension>> {
    let result = report(project, model, object)?;
    if let Some(w) = result.dimension_warnings.first() {
        bail!("Viewer dimensions for drawing {}: {}", w.drawing, w.message);
    }
    Ok(result.dimensions)
}

fn join_path(parent: &str, child: &str) -> String {
    if parent.is_empty() {
        child.to_owned()
    } else {
        format!("{parent}/{child}")
    }
}
