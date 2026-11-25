//! Continuous nominal clearance over the Cartesian product of two physical slider ranges.
use super::{Travel, moves, slider, topology_tolerance};
use crate::{
    inspection::{self, SolidClearance},
    kernel::Shape,
    project::{Model, Project},
};
use anyhow::{Context, Result, ensure};
use glam::{DMat4, DVec3};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{cmp::Ordering, collections::BinaryHeap};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Requirement {
    id: String,
    #[serde(rename = "ref")]
    assembly: String,
    metric: String,
    first: String,
    second: String,
    travels: [Travel; 2],
    minimum_mm: f64,
    max_evaluations: Option<usize>,
}

struct Motion {
    axis: DVec3,
    current: f64,
    moves: [bool; 2],
}

impl Motion {
    fn relative(&self) -> DVec3 {
        match self.moves {
            [true, false] => self.axis,
            [false, true] => -self.axis,
            _ => DVec3::ZERO,
        }
    }
}

#[derive(Clone, Copy, Serialize)]
struct Sample {
    positions_mm: [f64; 2],
    #[serde(flatten)]
    geometry: SolidClearance,
}

struct Workspace {
    shapes: [Shape; 2],
    limits: [[DVec3; 2]; 2],
    motion: [Motion; 2],
    margin: f64,
}

impl Workspace {
    fn position(&self, coordinates: [f64; 2], leaf: usize) -> DVec3 {
        self.motion
            .iter()
            .zip(coordinates)
            .filter(|(m, _)| m.moves[leaf])
            .map(|(m, q)| m.axis * (q - m.current))
            .sum()
    }

    fn measure(&self, coordinates: [f64; 2]) -> Result<Sample> {
        let placed = |leaf| -> Result<Shape> {
            let offset = self.position(coordinates, leaf);
            self.shapes[leaf]
                .transformed(DMat4::from_translation(offset).transpose().to_cols_array())
                .map_err(anyhow::Error::msg)
        };
        let geometry =
            inspection::solid_clearance(&placed(0)?, &placed(1)?).with_context(|| {
                format!("Measuring at physical slider positions {coordinates:?} mm")
            })?;
        Ok(Sample {
            positions_mm: coordinates,
            geometry,
        })
    }

    fn cell(&self, ranges: [[f64; 2]; 2], inherited: f64) -> Result<(Cell, Sample)> {
        let mid = ranges.map(|[lo, hi]| lo.midpoint(hi));
        let sample = self.measure(mid)?;
        // In the frame translating with the second leaf the first moves in a
        // parallelogram. A convex norm reaches its maximum at a vertex.
        let half: [DVec3; 2] = std::array::from_fn(|i| {
            let h = (ranges[i][1] - mid[i]).max(mid[i] - ranges[i][0]);
            h * self.motion[i].relative()
        });
        let radius = (half[0] + half[1])
            .length()
            .max((half[0] - half[1]).length());
        let from_witness = sample.geometry.distance_mm - radius;
        // The swept first box in the same relative frame encloses the solid at
        // every pose, including when the two axes are skew or collinear.
        let delta = self.position(mid, 0) - self.position(mid, 1);
        let spread = half[0].abs() + half[1].abs();
        let [a, b] = self.limits;
        let gap = (a[0] + delta - spread - b[1])
            .max(b[0] - (a[1] + delta + spread))
            .max(DVec3::ZERO);
        let lower = inherited
            .max(from_witness.max(gap.length()) - self.margin)
            .max(0.);
        ensure!(
            lower <= sample.geometry.distance_mm + self.margin,
            "Workspace bound exceeds native centre distance at {mid:?}"
        );
        let lengths = half.map(|v| v.length());
        let split_axis = usize::from(lengths[1] > lengths[0]);
        Ok((
            Cell {
                ranges,
                lower,
                split_axis,
                span: lengths[split_axis],
            },
            sample,
        ))
    }
}

struct Cell {
    ranges: [[f64; 2]; 2],
    lower: f64,
    split_axis: usize,
    span: f64,
}

// Lowest bound first. Among tied cells prefer the largest relative excursion.
impl Ord for Cell {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .lower
            .total_cmp(&self.lower)
            .then_with(|| self.span.total_cmp(&other.span))
            .then_with(|| other.ranges[0][0].total_cmp(&self.ranges[0][0]))
            .then_with(|| other.ranges[1][0].total_cmp(&self.ranges[1][0]))
    }
}
impl PartialOrd for Cell {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for Cell {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl Eq for Cell {}

pub(crate) fn report(project: &Project, model: &Model, check: &Value) -> Result<Value> {
    let req: Requirement = serde_json::from_value(check.clone())?;
    ensure!(
        req.metric == "workspace_clearance_mm",
        "Expected workspace_clearance_mm"
    );
    ensure!(
        req.first != req.second,
        "Expected two distinct leaf occurrences"
    );
    crate::parts::geometric_number(req.minimum_mm)?;
    ensure!(
        req.minimum_mm > 0.,
        "Workspace clearance requires a positive minimum_mm"
    );
    ensure!(
        req.travels[0].slider != req.travels[1].slider,
        "Expected two distinct physical sliders"
    );
    let budget = req.max_evaluations.unwrap_or(1025);
    ensure!(
        budget > 0,
        "max_evaluations must allow at least one centre measurement"
    );
    let install = |t: &Travel| -> Result<Motion> {
        for n in [t.from_mm, t.to_mm] {
            crate::parts::geometric_number(n)?;
        }
        ensure!(
            t.from_mm < t.to_mm,
            "Expected from_mm strictly less than to_mm for {}",
            t.slider
        );
        let (joint, prefix) = slider(project, model, &req.assembly, t)?;
        let moves = [&req.first, &req.second].map(|p| moves(&joint, &prefix, p));
        Ok(Motion {
            axis: joint.axis,
            current: joint.current,
            moves,
        })
    };
    let motion = [install(&req.travels[0])?, install(&req.travels[1])?];
    ensure!(
        motion.iter().all(|m| m.moves.iter().any(|b| *b)),
        "Each named slider must carry at least one checked leaf"
    );
    ensure!(
        motion.iter().any(|m| m.moves[0] != m.moves[1]),
        "The two leaves must have relative slider motion"
    );
    let ranges = req.travels.each_ref().map(|t| [t.from_mm, t.to_mm]);
    let leaves = [
        inspection::occurrence(model, &req.assembly, &req.first)?.1,
        inspection::occurrence(model, &req.assembly, &req.second)?.1,
    ];
    let bounds = leaves.each_ref().map(|s| s.bounds());
    let scale = bounds
        .into_iter()
        .flatten()
        .chain(ranges.into_iter().flatten())
        .chain(motion.each_ref().map(|m| m.current))
        .map(f64::abs)
        .fold(1., f64::max);
    let margin = topology_tolerance(&leaves[0])?
        + topology_tolerance(&leaves[1])?
        + 1e-6
        + 128. * f64::EPSILON * scale;
    let axes = motion.each_ref().map(
        |m| json!({"world":m.axis.to_array(),"moves_first":m.moves[0],"moves_second":m.moves[1]}),
    );
    let limits = bounds.map(|b| [DVec3::new(b[0], b[1], b[2]), DVec3::new(b[3], b[4], b[5])]);
    let workspace = Workspace {
        shapes: leaves,
        limits,
        motion,
        margin,
    };
    let (first, mut closest) = workspace.cell(ranges, 0.)?;
    let mut queue = BinaryHeap::from([first]);
    let mut evaluations = 1;
    let (status, reason) = loop {
        let cell = queue.peek().unwrap();
        if closest.geometry.distance_mm + margin < req.minimum_mm
            || closest.geometry.intersection_volume_mm3 > 0.
        {
            break ("failed", "measured_violation");
        }
        if cell.lower >= req.minimum_mm {
            break ("certified", "workspace_bounds");
        }
        if budget - evaluations < 2 {
            break ("indeterminate", "evaluation_budget");
        }
        let axis = cell.split_axis;
        let [lo, hi] = cell.ranges[axis];
        let mid = lo.midpoint(hi);
        if mid == lo || mid == hi {
            break ("indeterminate", "position_resolution");
        }
        let cell = queue.pop().unwrap();
        for range in [[lo, mid], [mid, hi]] {
            let mut half = cell.ranges;
            half[axis] = range;
            let (child, sample) = workspace.cell(half, cell.lower)?;
            let near = sample
                .geometry
                .distance_mm
                .total_cmp(&closest.geometry.distance_mm)
                .then_with(|| {
                    closest
                        .geometry
                        .intersection_volume_mm3
                        .total_cmp(&sample.geometry.intersection_volume_mm3)
                });
            if near.is_lt() {
                closest = sample;
            }
            queue.push(child);
        }
        evaluations += 2;
    };
    let weakest = queue.peek().unwrap();
    Ok(json!({
        "id":req.id,"ref":req.assembly,"metric":req.metric,"first":req.first,"second":req.second,
        "motion":"two_physical_sliders_other_coordinates_fixed",
        "sliders":req.travels.each_ref().map(|t| &t.slider),"ranges_mm":ranges,"axes":axes,
        "minimum_mm":req.minimum_mm,"measurement_margin_mm":margin,"status":status,"reason":reason,
        "evaluations":evaluations,"max_evaluations":budget,"lower_bound_mm":weakest.lower,
        "least_proven_rectangle_mm":weakest.ranges,"remaining_rectangles":queue.len(),"closest_observed":closest
    }))
}
