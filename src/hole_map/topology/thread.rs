use super::*;
use crate::threads::Geometry;
use anyhow::{Context, bail};

impl Topology {
    fn selected_thread_wall(
        &self,
        origin: DVec3,
        axis: DVec3,
        witness: DVec3,
        inward: bool,
    ) -> Result<Wall> {
        let mut seen = BTreeSet::new();
        let mut selected = None;
        for (&id, face) in &self.faces {
            if seen.contains(&id)
                || face.kind != CYLINDER
                || face.inward != inward
                || !parallel(face.axis, axis)
                || (face.origin - origin).cross(axis).length() > POS
                || ((witness - face.origin).cross(face.axis).length() - face.radius).abs() > POS
            {
                continue;
            }
            seen.extend(self.wall_faces(id));
            let Ok(wall) = self.complete_wall(id, origin, axis) else {
                continue;
            };
            if (witness - wall.start.center).dot(axis) <= POS
                || (wall.end.center - witness).dot(axis) <= POS
            {
                continue;
            }
            ensure!(selected.is_none(), "Ambiguous thread surface witness");
            selected = Some(wall);
        }
        selected.context("Witness must be inside an uninterrupted complete cylindrical thread wall with the declared axis and material side")
    }
    fn terminal_ring(
        &self,
        origin: DVec3,
        axis: DVec3,
        internal: bool,
        wall: &Wall,
    ) -> Result<(i32, Ring)> {
        let mut result = Vec::new();
        for (&id, f) in &self.faces {
            if f.kind != PLANE
                || f.axis.dot(axis) > -1. + ANG * ANG
                || !parallel(f.axis, axis)
                || (origin - f.origin).dot(axis).abs() > POS
            {
                continue;
            }
            for w in f.wires.iter().filter(|w| w.outer != internal) {
                if let Some(ring) =
                    Ring::from_edges(&w.edges, axis).filter(|r| r.center.distance(origin) <= POS)
                {
                    if !internal && f.wires.len() != 1 {
                        continue;
                    }
                    // A coplanar annular groove can surround the same centre.
                    // The shared edge identifies the actual direct opening.
                    if ring.edges == wall.start.edges {
                        return Ok((id, ring));
                    }
                    result.push((id, ring));
                }
            }
        }
        ensure!(result.len() <= 1, "Ambiguous thread end");
        result.pop().context(
            "Declared origin must be the measured centre of the opening or the external tip",
        )
    }
}
pub(crate) fn thread_geometry(
    solid: &Solid,
    origin: DVec3,
    axis: DVec3,
    witness: DVec3,
    internal: bool,
) -> Result<(Geometry, DVec3, DVec3)> {
    let topo = Topology::query(solid, origin, axis, true)?;
    let wall = topo.selected_thread_wall(origin, axis, witness, internal)?;
    let (end_face, ring) = topo.terminal_ring(origin, axis, internal, &wall)?;
    let origin = ring.center;
    let actual = topo.faces[wall.faces.first().context("Missing thread cylinder")?].axis;
    let axis = if actual.dot(axis) > 0. {
        actual
    } else {
        -actual
    };
    let datum = (wall.start.center - origin).dot(axis);
    let end = (wall.end.center - origin).dot(axis);
    ensure!(
        datum >= -POS,
        "Thread cylinder extends behind its stated entry or tip"
    );
    ensure!(
        !topo.axis_hits.iter().any(|t| *t < -POS),
        "Material obstructs the thread entry or extends beyond the stated tip"
    );
    let mut result = Geometry {
        modeled_diameter_mm: 2. * wall.start.radius,
        wall_start_mm: datum.max(0.),
        wall_end_mm: end,
        termination: None,
        drilled_depth_mm: None,
        bottom_limit_mm: None,
    };
    if !internal {
        if wall.start.edges != ring.edges {
            let touching = topo.across(&ring, &BTreeSet::from([end_face]));
            let cone = *touching.first().context("Missing tip wall")?;
            ensure!(
                topo.faces[&cone].kind == CONE && !topo.faces[&cone].inward,
                "Tip must directly meet stud cylinder or its lead chamfer"
            );
            let chamfer = topo.complete_wall(cone, origin, axis)?;
            ensure!(
                touching.is_subset(&chamfer.faces)
                    && chamfer.start.edges == ring.edges
                    && chamfer.end.edges == wall.start.edges
                    && chamfer.end.radius > chamfer.start.radius,
                "Tip chamfer does not connect to the marked cylinder"
            );
        }
        return Ok((result, origin, axis));
    }
    let frame = Frame {
        origin_mm: origin.to_array(),
        x_axis: axis.any_orthonormal_vector().to_array(),
        y_axis: (-axis).cross(axis.any_orthonormal_vector()).to_array(),
        z_axis: (-axis).to_array(),
    };
    let mut hole = Hole::at(&origin, ring.radius, &frame);
    topo.trace(end_face, ring, &frame, &mut hole, &topo.axis_hits)
        .map_err(|(_, reason)| anyhow::anyhow!("Unverified thread bore: {reason}"))?;
    let idx = hole
        .stages
        .iter()
        .position(|s| {
            s.geometry == "cylinder"
                && (s.from_mm - datum).abs() <= POS
                && (s.to_mm - end).abs() <= POS
                && (s.start_diameter_mm - result.modeled_diameter_mm).abs() <= POS
        })
        .context("Selected cylinder is not part of the stated bore")?;
    let physical_depth = hole.depth_mm.context("Missing bore termination")?;
    result.drilled_depth_mm = Some(physical_depth);
    result.termination = Some(hole.termination);
    let reduction = hole.stages[idx..].iter().find(|s| {
        s.start_diameter_mm < result.modeled_diameter_mm - POS
            || s.end_diameter_mm < result.modeled_diameter_mm - POS
    });
    result.bottom_limit_mm = reduction
        .map(|s| s.from_mm)
        .or_else(|| (hole.termination != "through").then_some(physical_depth));
    if !matches!(hole.termination, "through" | "blind_flat" | "blind_point") {
        bail!("Unsupported thread termination");
    }
    Ok((result, origin, axis))
}
