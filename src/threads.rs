//! Explicit, geometry-bound metric thread declarations on nominal solids.
mod interface;
mod shop;
use crate::{
    hole_map, inspection, parts,
    project::{self, Model},
};
use anyhow::{Context, Result, ensure};
use cadrum::{DMat4, DVec3, Solid};
pub use interface::interface_check;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
pub(crate) use shop::{audit_row, resolve_leaders};
use std::collections::BTreeSet;

#[derive(Deserialize, Serialize, Copy, Clone, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Internal,
    External,
}
#[derive(Deserialize, Serialize, Copy, Clone, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Hand {
    Left,
    Right,
}
impl Hand {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Declaration {
    id: String,
    kind: Kind,
    hand: Hand,
    class: String,
    origin: [Value; 3],
    axis: [Value; 3],
    surface_point: [Value; 3],
    nominal_diameter: Value,
    modeled_diameter: Value,
    pitch: Value,
    full_thread_start: Value,
    full_thread_length: Value,
}
#[derive(Clone, Serialize)]
pub struct Geometry {
    pub modeled_diameter_mm: f64,
    pub wall_start_mm: f64,
    pub wall_end_mm: f64,
    pub drilled_depth_mm: Option<f64>,
    pub termination: Option<&'static str>,
    pub bottom_limit_mm: Option<f64>,
}
#[derive(Clone, Serialize)]
pub struct Thread {
    pub id: String,
    pub kind: Kind,
    pub hand: Hand,
    pub class: String,
    pub designation: String,
    pub origin_mm: [f64; 3],
    pub axis: [f64; 3],
    pub surface_point_mm: [f64; 3],
    pub nominal_diameter_mm: f64,
    pub pitch_mm: f64,
    pub full_thread_start_mm: f64,
    pub full_thread_length_mm: f64,
    #[serde(flatten)]
    pub geometry: Geometry,
}
fn xyz(input: &[Value; 3], params: &Value) -> Result<DVec3> {
    Ok(DVec3::new(
        parts::geometric_value(&input[0], params)?,
        parts::geometric_value(&input[1], params)?,
        parts::geometric_value(&input[2], params)?,
    ))
}
pub(crate) fn build(spec: &Value, solid: &Solid) -> Result<Vec<Thread>> {
    let Some(items) = spec.get("threads") else {
        return Ok(vec![]);
    };
    let items = items.as_array().context("part.threads must be an array")?;
    let params = &spec["parameters"];
    let mut names = BTreeSet::new();
    let mut result = Vec::new();
    for item in items {
        let id = project::id(item)?;
        ensure!(
            names.insert(id.to_ascii_lowercase()),
            "Duplicate thread {id}"
        );
        let thread = build_one(item, params, solid).with_context(|| format!("Thread {id}"))?;
        for other in &result {
            let other: &Thread = other;
            if other.kind != thread.kind
                || (other.geometry.modeled_diameter_mm - thread.geometry.modeled_diameter_mm).abs()
                    > 1e-5
            {
                continue;
            }
            let axis = DVec3::from_array(thread.axis);
            let o = DVec3::from_array(other.origin_mm) - DVec3::from_array(thread.origin_mm);
            let b = DVec3::from_array(other.axis);
            if o.cross(axis).length() > 1e-5 || b.cross(axis).length() > 1e-7 {
                continue;
            }
            let start = o.dot(axis) + other.full_thread_start_mm * b.dot(axis);
            let end = start + other.full_thread_length_mm * b.dot(axis);
            let overlap = (thread.full_thread_start_mm + thread.full_thread_length_mm)
                .min(start.max(end))
                - thread.full_thread_start_mm.max(start.min(end));
            ensure!(
                overlap <= 1e-5,
                "Overlapping thread declarations {} and {id}",
                other.id
            );
        }
        result.push(thread);
    }
    Ok(result)
}
fn build_one(item: &Value, params: &Value, solid: &Solid) -> Result<Thread> {
    let d: Declaration = serde_json::from_value(crate::parameters::substitute(item, params)?)?;
    let n = |v: &Value| parts::geometric_value(v, params);
    let actual_diameter = n(&d.modeled_diameter)?;
    let major = n(&d.nominal_diameter)?;
    let pitch = n(&d.pitch)?;
    let start = n(&d.full_thread_start)?;
    let length = n(&d.full_thread_length)?;
    ensure!(
        major > 0. && pitch > 0. && actual_diameter > 0. && start >= 0. && length > 0.,
        "Expected positive thread dimensions and nonnegative full thread start"
    );
    let internal = d.kind == Kind::Internal;
    if internal {
        ensure!(
            matches!(d.class.as_str(), "4H" | "5H" | "6H" | "7H" | "6G"),
            "Unsupported internal metric tolerance class"
        );
        ensure!(
            actual_diameter < major && major - actual_diameter < 3_f64.sqrt() * pitch,
            "Pilot must lie inside the nominal diameter and within the sharp 60-degree V profile"
        );
    } else {
        ensure!(
            matches!(d.class.as_str(), "4h" | "6h" | "6g" | "6f" | "6e"),
            "Unsupported external metric tolerance class"
        );
        ensure!(
            (actual_diameter - major).abs() < 1e-5,
            "Simplified external shaft must use nominal major diameter"
        );
    }
    let origin = xyz(&d.origin, params)?;
    let axis = xyz(&d.axis, params)?
        .try_normalize()
        .context("Zero thread direction")?;
    let witness = xyz(&d.surface_point, params)?;
    let (geo, origin, axis) = hole_map::thread_geometry(solid, origin, axis, witness, internal)?;
    let delta = witness - origin;
    let center = origin + axis * delta.dot(axis);
    let witness = center
        + (witness - center)
            .try_normalize()
            .context("Invalid radial witness")?
            * (geo.modeled_diameter_mm / 2.);
    ensure!(
        (geo.modeled_diameter_mm - actual_diameter).abs() <= 1e-5,
        "Declared modeled diameter {actual_diameter} differs from measured {} mm",
        geo.modeled_diameter_mm
    );
    ensure!(
        start >= geo.wall_start_mm - 1e-5 && start + length <= geo.wall_end_mm + 1e-5,
        "Full thread interval must fit the measured cylindrical wall [{}, {}] mm",
        geo.wall_start_mm,
        geo.wall_end_mm
    );
    let designation = format!(
        "M{major} x {pitch} - {}{}",
        d.class,
        if d.hand == Hand::Left { " LH" } else { "" }
    );
    Ok(Thread {
        id: d.id,
        kind: d.kind,
        hand: d.hand,
        class: d.class,
        designation,
        origin_mm: origin.to_array(),
        axis: axis.to_array(),
        surface_point_mm: witness.to_array(),
        nominal_diameter_mm: major,
        pitch_mm: pitch,
        full_thread_start_mm: start,
        full_thread_length_mm: length,
        geometry: geo,
    })
}
impl Thread {
    fn located(&self, pose: Option<[f64; 16]>) -> Self {
        let mut t = self.clone();
        if let Some(mat) = pose {
            let m = DMat4::from_cols_array(&mat).transpose();
            let p = |v| m.transform_point3(DVec3::from_array(v)).to_array();
            t.origin_mm = p(self.origin_mm);
            t.surface_point_mm = p(self.surface_point_mm);
            t.axis = m
                .transform_vector3(DVec3::from_array(self.axis))
                .normalize()
                .to_array();
        }
        t
    }
}
pub(crate) fn located(model: &Model, root: &str, path: &str) -> Result<Vec<Thread>> {
    let (part, _, pose) = inspection::occurrence_definition(model, root, path)?;
    Ok(model
        .part_threads(part)
        .iter()
        .map(|t| t.located(pose))
        .collect())
}
pub fn inspect(model: &Model, root: &str, occurrence: Option<&str>) -> Result<Value> {
    model.shape(root)?;
    let paths = match occurrence {
        Some(p) => vec![p],
        None => match model.leaves(root) {
            Ok(leaves) => leaves.iter().map(|l| l.path.as_str()).collect(),
            Err(_) => vec![root],
        },
    };
    let mut out = Vec::new();
    for path in paths {
        let (part, _, _) = inspection::occurrence_definition(model, root, path)?;
        for t in located(model, root, path)? {
            let mut row = json!(t);
            row["occurrence"] = json!(path);
            row["part"] = json!(part);
            out.push(row);
        }
    }
    Ok(json!({"ref":root,"units":"mm","threads":out}))
}
