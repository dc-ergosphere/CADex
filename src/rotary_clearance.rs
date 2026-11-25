//! Conservative continuous distance bounds for one independently positioned revolute mate.
use crate::{
    assemblies::JointKind,
    inspection::{self, SolidClearance},
    installed_joint, integrity,
    kernel::Shape,
    project::{Model, Project},
    travel_clearance::topology_tolerance,
};
use anyhow::{Context, Result, ensure};
use glam::{DMat4, DVec3};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{cmp::Ordering, collections::BinaryHeap, f64::consts::PI};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rotation {
    revolute: String,
    from_deg: f64,
    to_deg: f64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Requirement {
    id: String,
    #[serde(rename = "ref")]
    assembly: String,
    metric: String,
    first: String,
    second: String,
    rotation: Rotation,
    minimum_mm: f64,
    max_evaluations: Option<usize>,
}

#[derive(Clone, Copy, Serialize)]
struct Sample {
    angle_deg: f64,
    #[serde(flatten)]
    geometry: SolidClearance,
}
impl Sample {
    fn nearer(self, other: Self) -> Self {
        let order = self
            .geometry
            .distance_mm
            .total_cmp(&other.geometry.distance_mm)
            .then_with(|| {
                other
                    .geometry
                    .intersection_volume_mm3
                    .total_cmp(&self.geometry.intersection_volume_mm3)
            });
        if order.is_gt() { other } else { self }
    }
}
#[derive(Clone, Copy)]
struct Interval {
    left: Sample,
    right: Sample,
    lower: f64,
}
fn chord(radius: f64, angular_distance: f64) -> f64 {
    2. * radius * (0.5 * angular_distance.min(PI)).sin()
}
impl Interval {
    fn new(left: Sample, right: Sample, radius: f64, margin: f64) -> Result<Self> {
        let span = (right.angle_deg - left.angle_deg).to_radians();
        let d0 = left.geometry.distance_mm;
        let d1 = right.geometry.distance_mm;
        ensure!(
            (d1 - d0).abs() <= chord(radius, span) + 2. * margin,
            "Native distances at {} and {} degrees exceed the rigid angular displacement bound",
            left.angle_deg,
            right.angle_deg
        );
        // Every intermediate angle is within span/2 of one endpoint. The
        // saturation at pi is essential on sectors spanning complete turns.
        let nearest = d0.min(d1) - chord(radius, span / 2.);
        // Adding the two endpoint Lipschitz inequalities cancels the
        // unknown angular station. This improves the bound for unequal gaps.
        let average = 0.5 * (d0 + d1 - radius * span);
        let lower = (nearest.max(average) - margin).max(0.);
        Ok(Self { left, right, lower })
    }
}
impl Ord for Interval {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .lower
            .total_cmp(&self.lower)
            .then_with(|| {
                (self.right.angle_deg - self.left.angle_deg)
                    .total_cmp(&(other.right.angle_deg - other.left.angle_deg))
            })
            .then_with(|| other.left.angle_deg.total_cmp(&self.left.angle_deg))
    }
}
impl PartialOrd for Interval {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for Interval {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl Eq for Interval {}

fn bounds(shape: &Shape) -> Result<[DVec3; 2]> {
    let [solid] = shape.0.as_slice() else {
        anyhow::bail!("Expected a single installed solid leaf")
    };
    let [lo, hi] = integrity::optimal_bounds(solid)?;
    Ok([DVec3::from(lo.to_array()), DVec3::from(hi.to_array())])
}
fn radial_bound(bounds: [DVec3; 2], axis: DVec3, origin: DVec3) -> f64 {
    let [lo, hi] = bounds;
    let mut radius = 0f64;
    // Distance to a line is convex. Its maximum on a box is bounded by the
    // maximum on its vertices, including for a tilted axis outside the box.
    for x in [lo.x, hi.x] {
        for y in [lo.y, hi.y] {
            for z in [lo.z, hi.z] {
                radius = radius.max((DVec3::new(x, y, z) - origin).cross(axis).length());
            }
        }
    }
    radius
}

pub(crate) fn report(project: &Project, model: &Model, check: &Value) -> Result<Value> {
    let r: Requirement = serde_json::from_value(check.clone())?;
    ensure!(
        r.metric == "rotary_clearance_mm",
        "Expected rotary_clearance_mm"
    );
    let [from, to] = [r.rotation.from_deg, r.rotation.to_deg];
    ensure!(
        from.is_finite() && to.is_finite() && from < to && (to - from).is_finite(),
        "Expected finite increasing unwrapped from_deg and to_deg"
    );
    ensure!(
        crate::parts::geometric_number(r.minimum_mm)? > 0.,
        "Rotary clearance needs positive minimum_mm"
    );
    let budget = r.max_evaluations.unwrap_or(257);
    ensure!(budget >= 2, "max_evaluations must allow both endpoints");
    ensure!(
        r.first != r.second,
        "Expected two distinct leaf occurrences"
    );
    let (joint, prefix) = installed_joint::resolve(
        project,
        model,
        &r.assembly,
        &r.rotation.revolute,
        [from, to],
        JointKind::Revolute,
    )?;
    let moves_first = installed_joint::moves(&joint, &prefix, &r.first);
    ensure!(
        moves_first != installed_joint::moves(&joint, &prefix, &r.second),
        "Exactly one checked leaf must move with revolute {}",
        r.rotation.revolute
    );
    let a = inspection::occurrence(model, &r.assembly, &r.first)?.1;
    let b = inspection::occurrence(model, &r.assembly, &r.second)?.1;
    let (moving, fixed) = if moves_first { (&a, &b) } else { (&b, &a) };
    let moving_box = bounds(moving)?;
    let fixed_box = bounds(fixed)?;
    let model_scale = moving_box
        .into_iter()
        .chain(fixed_box)
        .chain([joint.origin])
        .map(|v| v.abs().max_element())
        .fold(1., f64::max);
    let moving_tolerance = topology_tolerance(moving)?;
    let fixed_tolerance = topology_tolerance(fixed)?;
    let raw_radius = radial_bound(moving_box, joint.axis, joint.origin);
    let radius_margin =
        3_f64.sqrt() * (moving_tolerance + 1e-6) + 128. * f64::EPSILON * model_scale;
    let radius = raw_radius + radius_margin;
    let angle_scale = from
        .abs()
        .max(to.abs())
        .max(joint.current.abs())
        .to_radians();
    let margin = moving_tolerance
        + fixed_tolerance
        + 1e-6
        + 128. * f64::EPSILON * (model_scale + radius * (1. + angle_scale));
    ensure!(
        radius.is_finite() && margin.is_finite(),
        "Rotation extent or numerical margin exceeds supported precision"
    );
    let measure = |angle_deg: f64| -> Result<Sample> {
        // Reduce each operand first so the pose is periodic even for sectors
        // crossing zero and for negative or multi-turn joint coordinates.
        let delta = (angle_deg.rem_euclid(360.) - joint.current.rem_euclid(360.)).to_radians();
        let pose = DMat4::from_translation(joint.origin)
            * DMat4::from_axis_angle(joint.axis, delta)
            * DMat4::from_translation(-joint.origin);
        let placed = moving
            .transformed(pose.transpose().to_cols_array())
            .map_err(anyhow::Error::msg)?;
        let geometry = if moves_first {
            inspection::solid_clearance(&placed, fixed)
        } else {
            inspection::solid_clearance(fixed, &placed)
        }
        .with_context(|| format!("{} against {} at {} degrees", r.first, r.second, angle_deg))?;
        Ok(Sample {
            angle_deg,
            geometry,
        })
    };
    let (left, right) = (measure(from)?, measure(to)?);
    let mut closest = left.nearer(right);
    let mut samples = vec![left, right];
    let mut pending = BinaryHeap::from([Interval::new(left, right, radius, margin)?]);
    let (status, reason) = loop {
        let weakest = pending.peek().unwrap();
        if closest.geometry.intersection_volume_mm3 > 0.
            || closest.geometry.distance_mm + margin < r.minimum_mm
        {
            break ("failed", "measured_violation");
        }
        if weakest.lower >= r.minimum_mm {
            break ("certified", "interval_bounds");
        }
        if samples.len() >= budget {
            break ("indeterminate", "evaluation_budget");
        }
        let mid = weakest.left.angle_deg.midpoint(weakest.right.angle_deg);
        if mid == weakest.left.angle_deg || mid == weakest.right.angle_deg {
            break ("indeterminate", "angle_resolution");
        }
        let measured = measure(mid)?;
        closest = closest.nearer(measured);
        samples.push(measured);
        let old = pending.pop().unwrap();
        pending.push(Interval::new(old.left, measured, radius, margin)?);
        pending.push(Interval::new(measured, old.right, radius, margin)?);
    };
    let weakest = *pending.peek().unwrap();
    let mut intervals = pending.into_vec();
    intervals.sort_by(|a, b| a.left.angle_deg.total_cmp(&b.left.angle_deg));
    let proof: Vec<_> = intervals
        .iter()
        .map(|i| json!({"range_deg":[i.left.angle_deg,i.right.angle_deg],"lower_bound_mm":i.lower}))
        .collect();
    samples.sort_by(|a, b| a.angle_deg.total_cmp(&b.angle_deg));
    Ok(json!({
        "id":r.id,"metric":r.metric,"ref":r.assembly,"first":r.first,"second":r.second,"revolute":r.rotation.revolute,
        "moving_occurrence":if moves_first {&r.first}else{&r.second},"motion":"physical_revolute_other_coordinates_fixed",
        "range_deg":[from,to],"current_deg":joint.current,"minimum_mm":r.minimum_mm,"status":status,"reason":reason,
        "axis_world":joint.axis.to_array(),"pivot_world_mm":joint.origin.to_array(),"moving_bounds_world_mm":moving_box.map(|v|v.to_array()),
        "radius_bound_mm":radius,"radius_margin_mm":radius_margin,"measurement_margin_mm":margin,
        "moving_topology_tolerance_mm":moving_tolerance,"fixed_topology_tolerance_mm":fixed_tolerance,
        "max_evaluations":budget,"evaluations":samples.len(),"lower_bound_mm":weakest.lower,
        "least_proven_interval_deg":[weakest.left.angle_deg,weakest.right.angle_deg],"closest_observed":closest,
        "samples":samples,"intervals":proof
    }))
}
