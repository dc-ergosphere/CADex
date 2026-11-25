//! Continuous nominal clearance for one independently positioned physical slider.
use crate::{
    assemblies, inspection,
    kernel::Shape,
    project::{Model, Project, evaluated_spec},
};
use anyhow::{Context, Result, ensure};
use glam::DMat4;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{cmp::Ordering, collections::BinaryHeap};

mod workspace;
pub(crate) use workspace::report as workspace_report;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Travel {
    slider: String,
    from_mm: f64,
    to_mm: f64,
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
    travel: Travel,
    minimum_mm: f64,
    max_evaluations: Option<usize>,
}

fn assembly_spec(project: &Project, id: &str) -> Result<Value> {
    let spec = project
        .assemblies
        .iter()
        .find(|a| a["id"] == id)
        .with_context(|| format!("Expected an assembly for slider clearance, got {id}"))?;
    evaluated_spec(project, spec)
}

/// Follow the occurrence tree down to the one physical joint. Other uses of
/// the same assembly definition keep their own placement and joint coordinates.
fn slider(
    project: &Project,
    model: &Model,
    root: &str,
    travel: &Travel,
) -> Result<(assemblies::Slider, String)> {
    let mut owner = root;
    let mut world = DMat4::IDENTITY;
    let path = &travel.slider;
    let mut components = path.split('/').peekable();
    while let Some(id) = components.next() {
        let child = model
            .children(owner)?
            .iter()
            .find(|c| c.path == id)
            .with_context(|| format!("Unknown slider occurrence {path} in {root}"))?;
        world *= DMat4::from_cols_array(&child.transform).transpose();
        if components.peek().is_none() {
            let joint = assemblies::slider(
                &assembly_spec(project, owner)?,
                id,
                world,
                model.datums(&child.reference)?,
                [travel.from_mm, travel.to_mm],
            )
            .map_err(anyhow::Error::msg)?;
            let prefix = path.strip_suffix(id).unwrap();
            return Ok((joint, prefix.to_string()));
        }
        owner = &child.reference;
    }
    anyhow::bail!("Missing slider occurrence")
}

fn moves(joint: &assemblies::Slider, prefix: &str, path: &str) -> bool {
    path.strip_prefix(prefix)
        .and_then(|tail| tail.split('/').next())
        .is_some_and(|id| joint.moving.contains(id))
}

#[derive(Clone, Copy, Serialize)]
struct Sample {
    position_mm: f64,
    #[serde(flatten)]
    geometry: inspection::SolidClearance,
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

struct Interval {
    left: Sample,
    right: Sample,
    lower: f64,
}

impl Interval {
    fn new(left: Sample, right: Sample, margin: f64) -> Result<Self> {
        // d(p) >= d(left) - (p-left), and d(p) >= d(right) - (right-p).
        // Averaging cancels p. This bound holds on the whole closed interval.
        let span = right.position_mm - left.position_mm;
        ensure!(
            (left.geometry.distance_mm - right.geometry.distance_mm).abs() <= span + 2. * margin,
            "Native distances {} and {} mm at {} and {} mm are inconsistent with rigid slider translation",
            left.geometry.distance_mm,
            right.geometry.distance_mm,
            left.position_mm,
            right.position_mm
        );
        let lower = 0.5 * (left.geometry.distance_mm + right.geometry.distance_mm - span) - margin;
        Ok(Self {
            left,
            right,
            lower: lower.max(0.),
        })
    }
}

// Work on the least proven interval first, with a deterministic tie break.
impl Ord for Interval {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .lower
            .total_cmp(&self.lower)
            .then_with(|| {
                (self.right.position_mm - self.left.position_mm)
                    .total_cmp(&(other.right.position_mm - other.left.position_mm))
            })
            .then_with(|| other.left.position_mm.total_cmp(&self.left.position_mm))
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

fn topology_tolerance(shape: &Shape) -> Result<f64> {
    shape.0.iter().try_fold(0_f64, |max, solid| {
        Ok(max.max(crate::integrity::topology_tolerance(solid)?))
    })
}

pub(crate) fn report(project: &Project, model: &Model, check: &Value) -> Result<Value> {
    let root = check["ref"].as_str().context("Expected assembly ref")?;
    let req: Requirement = serde_json::from_value(check.clone())?;
    ensure!(
        req.metric == "travel_clearance_mm",
        "Expected travel_clearance_mm"
    );
    let (from, to) = (req.travel.from_mm, req.travel.to_mm);
    for n in [from, to, req.minimum_mm] {
        crate::parts::geometric_number(n)?;
    }
    ensure!(from < to, "Expected from_mm strictly less than to_mm");
    ensure!(
        req.minimum_mm > 0.,
        "Continuous travel clearance needs a positive minimum_mm"
    );
    let budget = req.max_evaluations.unwrap_or(257);
    ensure!(
        budget >= 2,
        "max_evaluations must allow both endpoints (at least 2)"
    );
    ensure!(
        req.first != req.second,
        "Expected two distinct leaf occurrences"
    );
    let (_, first) = inspection::occurrence(model, root, &req.first)?;
    let (_, second) = inspection::occurrence(model, root, &req.second)?;
    let (joint, prefix) = slider(project, model, root, &req.travel)?;
    let first_moves = moves(&joint, &prefix, &req.first);
    ensure!(
        first_moves != moves(&joint, &prefix, &req.second),
        "Exactly one checked leaf must move with slider {} (first {}, second {})",
        req.travel.slider,
        req.first,
        req.second
    );
    let (moving, fixed) = if first_moves {
        (&first, &second)
    } else {
        (&second, &first)
    };
    // Account for the tolerances stored on native and imported topology, OCCT
    // distance resolution, and rounding at the scale of the posed geometry.
    let scale = first
        .bounds()
        .into_iter()
        .chain(second.bounds())
        .chain([from, to, joint.current])
        .map(f64::abs)
        .fold(1., f64::max);
    let margin = topology_tolerance(moving)?
        + topology_tolerance(fixed)?
        + 1e-6
        + 32. * f64::EPSILON * scale;
    let measure = |position_mm| -> Result<Sample> {
        let delta = DMat4::from_translation(joint.axis * (position_mm - joint.current));
        let placed = moving
            .transformed(delta.transpose().to_cols_array())
            .map_err(anyhow::Error::msg)?;
        let geometry = if first_moves {
            inspection::solid_clearance(&placed, fixed)
        } else {
            inspection::solid_clearance(fixed, &placed)
        }
        .with_context(|| {
            format!(
                "Measuring {} and {} at {} = {position_mm} mm",
                req.first, req.second, req.travel.slider
            )
        })?;
        Ok(Sample {
            position_mm,
            geometry,
        })
    };
    let left = measure(from)?;
    let right = measure(to)?;
    let mut evaluations = 2;
    let mut closest = left.nearer(right);
    let mut pending = BinaryHeap::from([Interval::new(left, right, margin)?]);
    let (status, reason) = loop {
        let interval = pending.peek().unwrap();
        if closest.geometry.distance_mm + margin < req.minimum_mm
            || closest.geometry.intersection_volume_mm3 > 0.
        {
            break ("failed", "measured_violation");
        }
        if interval.lower >= req.minimum_mm {
            break ("certified", "interval_bounds");
        }
        if evaluations == budget {
            break ("indeterminate", "evaluation_budget");
        }
        let mid = interval
            .left
            .position_mm
            .midpoint(interval.right.position_mm);
        if mid == interval.left.position_mm || mid == interval.right.position_mm {
            break ("indeterminate", "position_resolution");
        }
        let sample = measure(mid)?;
        evaluations += 1;
        closest = closest.nearer(sample);
        let interval = pending.pop().unwrap();
        pending.push(Interval::new(interval.left, sample, margin)?);
        pending.push(Interval::new(sample, interval.right, margin)?);
    };
    let weakest = pending.peek().unwrap();
    Ok(
        json!({"id":req.id,"metric":req.metric,"ref":req.assembly,"first":req.first,"second":req.second,
        "slider":req.travel.slider,"range_mm":[from,to],"minimum_mm":req.minimum_mm,
        "motion":"physical_slider_other_coordinates_fixed",
        "moving_occurrence":if first_moves {&req.first} else {&req.second},
        "axis_world":joint.axis.to_array(),"relative_speed_bound_mm_per_mm":1,
        "status":status,"reason":reason,"evaluations":evaluations,"max_evaluations":budget,
        "measurement_margin_mm":margin,"lower_bound_mm":weakest.lower,
        "least_proven_interval_mm":[weakest.left.position_mm,weakest.right.position_mm],
        "closest_observed":closest}),
    )
}
