use crate::{kernel::Shape, project::Model};
use anyhow::{Context, Result, ensure};
use cadrum::{DVec3, SurfaceKind};
use serde_json::{Value, json};

pub(crate) fn occurrence_definition<'a>(
    model: &'a Model,
    root: &'a str,
    path: &str,
) -> Result<(&'a str, &'a Shape, Option<[f64; 16]>)> {
    let root_shape = model.shape(root)?;
    if let Ok(leaves) = model.leaves(root) {
        let leaf = leaves
            .iter()
            .find(|v| v.path == path)
            .with_context(|| format!("Unknown leaf occurrence {path} in {root}"))?;
        Ok((
            &leaf.reference,
            model.shape(&leaf.reference)?,
            Some(leaf.transform),
        ))
    } else {
        ensure!(
            path == root,
            "Unknown occurrence {path} in single part {root}"
        );
        Ok((root, root_shape, None))
    }
}

pub(crate) fn occurrence<'a>(
    model: &'a Model,
    root: &'a str,
    path: &str,
) -> Result<(&'a str, Shape)> {
    let (part, shape, transform) = occurrence_definition(model, root, path)?;
    let placed = match transform {
        Some(matrix) => shape.transformed(matrix).map_err(anyhow::Error::msg)?,
        None => shape.clone(),
    };
    Ok((part, placed))
}

pub(crate) fn verify_pick(
    model: &Model,
    root: &str,
    path: &str,
    part: &str,
    index: usize,
    point: [f64; 3],
) -> Result<()> {
    let (reference, shape) = occurrence(model, root, path)?;
    ensure!(
        part == reference,
        "Selected part does not match occurrence {path}"
    );
    let face = shape
        .0
        .iter()
        .flat_map(|s| s.iter_face())
        .nth(index)
        .context("Selected face index does not exist")?;
    let query = DVec3::from_array(point);
    // Viewer vertices use 0.025 mm linear deflection and rounded world coordinates.
    ensure!(
        query.is_finite() && face.project(query).0.distance(query) <= 0.03,
        "Selected point misses the indicated face"
    );
    Ok(())
}

pub fn clearance(model: &Model, assembly: &str, first: &str, second: &str) -> Result<Value> {
    ensure!(first != second, "Specify two distinct occurrences");
    let (_, a) = occurrence(model, assembly, first)?;
    let (_, b) = occurrence(model, assembly, second)?;
    let pair = solid_clearance(&a, &b)?;
    Ok(
        json!({"assembly":assembly, "first":first, "second":second, "distance_mm":pair.distance_mm,
       "witness_first_mm":pair.witness_first_mm, "witness_second_mm":pair.witness_second_mm,
       "intersection_volume_mm3":pair.intersection_volume_mm3}),
    )
}

#[derive(Clone, Copy, serde::Serialize)]
pub(crate) struct SolidClearance {
    pub distance_mm: f64,
    pub witness_first_mm: [f64; 3],
    pub witness_second_mm: [f64; 3],
    pub intersection_volume_mm3: f64,
}

pub(crate) fn solid_clearance(a: &Shape, b: &Shape) -> Result<SolidClearance> {
    let mut best = (f64::INFINITY, [0.; 3], [0.; 3]);
    for left in &a.0 {
        for right in &b.0 {
            let pair = crate::integrity::clearance(left, right)?;
            if pair.0 < best.0 {
                best = pair;
            }
        }
    }
    let overlap = a.common_volume(b).map_err(anyhow::Error::msg)?;
    ensure!(
        best.0.is_finite() && overlap.is_finite() && overlap >= 0.,
        "Invalid solid clearance"
    );
    Ok(SolidClearance {
        distance_mm: if overlap > 0. { 0. } else { best.0 },
        witness_first_mm: best.1,
        witness_second_mm: best.2,
        intersection_volume_mm3: overlap,
    })
}

pub fn surface(
    model: &Model,
    root: &str,
    path: Option<&str>,
    point: [f64; 3],
    tolerance: f64,
) -> Result<Value> {
    ensure!(
        point.iter().all(|n| n.is_finite()) && tolerance.is_finite() && tolerance >= 0.,
        "Expected finite coordinates and nonnegative tolerance"
    );
    let placed = path
        .map(|s| occurrence(model, root, s).map(|(_, shape)| shape))
        .transpose()?;
    let shape = match &placed {
        Some(shape) => shape,
        None => model.shape(root)?,
    };
    let query = DVec3::from_array(point);
    let mut candidates = Vec::new();
    let mut nearest = f64::INFINITY;
    for (ordinal, face) in shape.0.iter().flat_map(|s| s.iter_face()).enumerate() {
        let (hit, normal) = face.project(query);
        let distance = hit.distance(query);
        nearest = nearest.min(distance);
        if distance > tolerance {
            continue;
        }
        let geometry=face.surface().map(|s|{
            let parameters=match s.kind{
                SurfaceKind::Plane=>json!({"kind":"plane"}),
                SurfaceKind::Cylinder{radius}=>json!({"kind":"cylinder","radius_mm":radius}),
                SurfaceKind::Cone{radius,semi_angle}=>json!({"kind":"cone","reference_radius_mm":radius,"semi_angle_deg":semi_angle.to_degrees()}),
                SurfaceKind::Sphere{radius}=>json!({"kind":"sphere","radius_mm":radius}),
                SurfaceKind::Torus{major_radius,minor_radius}=>json!({"kind":"torus","major_radius_mm":major_radius,"minor_radius_mm":minor_radius}),
            };
            json!({"surface":parameters,"origin_mm":s.origin.to_array(),"axis":s.axis_z.to_array()})
        });
        candidates.push(json!({"face_index":ordinal,"point_mm":hit.to_array(),"normal":normal.to_array(),"distance_mm":distance,"area_mm2":face.area(),"geometry":geometry}));
    }
    candidates.sort_by(|a, b| {
        a["distance_mm"]
            .as_f64()
            .unwrap()
            .total_cmp(&b["distance_mm"].as_f64().unwrap())
    });
    Ok(
        json!({"object":root,"occurrence":path,"query_mm":point,"closest_distance_mm":nearest,"matches":candidates}),
    )
}
