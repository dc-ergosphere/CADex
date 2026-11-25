//! Measure the relation between supporting axes of selected, trimmed cylinders.
use crate::{inspection::occurrence_definition, project::Model};
use anyhow::{Context, Result, bail, ensure};
use cadrum::SurfaceKind;
use glam::{DMat4, DVec3};
use serde_json::{Value, json};

pub const DEFAULT_PICK_MM: f64 = 0.001;

struct Cylinder {
    index: usize,
    diameter: f64,
    surface_point: DVec3,
    direction: DVec3,
    station: DVec3,
    pick_distance: f64,
}

fn select(
    model: &Model,
    object: &str,
    occurrence: &str,
    point: [f64; 3],
    tolerance: f64,
) -> Result<(Cylinder, Value)> {
    let (part, shape, matrix) = occurrence_definition(model, object, occurrence)?;
    for n in point {
        crate::parts::geometric_number(n)?;
    }
    let query = cadrum::DVec3::from_array(point);
    let world = matrix.map_or(DMat4::IDENTITY, |m| DMat4::from_cols_array(&m).transpose());
    let mut hits = Vec::new();
    let mut nearest = f64::INFINITY;
    for (index, face) in shape.0.iter().flat_map(|s| s.iter_face()).enumerate() {
        let Some(surface) = face.surface() else {
            continue;
        };
        let SurfaceKind::Cylinder { radius } = surface.kind else {
            continue;
        };
        // Cadrum's checked OCCT projection includes trimmed edges and holes.
        // Its high-level wrapper panics on native failure; keep that a command error.
        let (hit, _) =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| face.project(query)))
                .map_err(|_| {
                    anyhow::anyhow!("Native projection failed for cylindrical face {index}")
                })?;
        let distance = hit.distance(query);
        ensure!(
            distance.is_finite(),
            "Invalid projection onto cylinder {index}"
        );
        nearest = nearest.min(distance);
        if distance > tolerance {
            continue;
        }
        let dir = DVec3::from_array(surface.axis_z.to_array())
            .try_normalize()
            .context("Invalid cylinder axis")?;
        let origin = DVec3::from_array(surface.origin.to_array());
        let local = DVec3::from_array(hit.to_array());
        let centre = origin + dir * dir.dot(local - origin);
        let selected = Cylinder {
            index,
            diameter: 2. * radius,
            pick_distance: distance,
            surface_point: world.transform_point3(local),
            station: world.transform_point3(centre),
            direction: world
                .transform_vector3(dir)
                .try_normalize()
                .context("Invalid placed cylinder axis")?,
        };
        ensure!(
            selected.station.is_finite()
                && selected.surface_point.is_finite()
                && selected.diameter.is_finite()
                && selected.diameter > 0.,
            "Invalid placed cylinder {index}"
        );
        hits.push(selected);
    }
    if hits.is_empty() {
        if nearest.is_finite() {
            bail!(
                "Local point {point:?} misses every trimmed cylindrical face on {occurrence} ({part}). Nearest cylinder is {nearest} mm away, pick tolerance {tolerance} mm"
            );
        }
        bail!("No native cylindrical faces on {occurrence} ({part})");
    }
    if hits.len() > 1 {
        let candidates: Vec<_> = hits
            .iter()
            .map(|h| (h.index, h.diameter, h.pick_distance))
            .collect();
        bail!(
            "Ambiguous cylinder selection at local point {point:?} on {occurrence} ({part}). Candidate (face index, diameter mm, distance mm): {candidates:?}. Pick a point in the interior of one cylindrical face or reduce pick_tolerance_mm"
        );
    }
    let c = hits.pop().unwrap();
    let evidence = json!({"occurrence":occurrence,"part":part,"face_index":c.index,"diameter_mm":c.diameter,
        "query_local_mm":point,"pick_distance_mm":c.pick_distance,"surface_point_world_mm":c.surface_point.to_array(),
        "station_world_mm":c.station.to_array(),"axis_world":c.direction.to_array()});
    Ok((c, evidence))
}

/// A transverse displacement at one selected station. Using the opposite
/// line's unit direction avoids ill-conditioning when the axes approach parallel.
fn station_offset(from: &Cylinder, to: &Cylinder) -> (f64, [f64; 3]) {
    let delta = from.station - to.station;
    let foot = to.station + to.direction * to.direction.dot(delta);
    (delta.cross(to.direction).length(), foot.to_array())
}

pub fn inspect(
    model: &Model,
    object: &str,
    first: (&str, [f64; 3]),
    second: (&str, [f64; 3]),
    tolerance: f64,
) -> Result<Value> {
    ensure!(
        tolerance.is_finite() && tolerance >= 0.,
        "Expected finite, nonnegative pick tolerance in mm"
    );
    let (a, left) = select(model, object, first.0, first.1, tolerance)
        .with_context(|| format!("First cylinder on {} in {object}", first.0))?;
    let (b, right) = select(model, object, second.0, second.1, tolerance)
        .with_context(|| format!("Second cylinder on {} in {object}", second.0))?;
    ensure!(
        first.0 != second.0 || a.index != b.index,
        "Select two distinct cylindrical faces"
    );
    let angle = a
        .direction
        .cross(b.direction)
        .length()
        .atan2(a.direction.dot(b.direction).abs())
        .to_degrees();
    let (left_distance, left_foot) = station_offset(&a, &b);
    let (right_distance, right_foot) = station_offset(&b, &a);
    Ok(
        json!({"object":object, "first":left,"second":right,"pick_tolerance_mm":tolerance,
        "axis_angle_deg":angle, "axis_offset_mm":left_distance.max(right_distance),
        "first_station_to_second_axis_mm":left_distance, "first_station_on_second_axis_world_mm":left_foot,
        "second_station_to_first_axis_mm":right_distance, "second_station_on_first_axis_world_mm":right_foot}),
    )
}
