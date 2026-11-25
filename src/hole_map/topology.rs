mod thread;
use super::{Frame, Hole, Opening, Stage};
use anyhow::{Context, Result, ensure};
use cadrum::{DVec3, Solid};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    ffi::{c_char, c_void},
};
pub(crate) use thread::thread_geometry;

const POS: f64 = 1e-5;
const ANG: f64 = 1e-7;
const PLANE: i32 = 0;
const CYLINDER: i32 = 1;
const CONE: i32 = 2;
const CIRCLE: i32 = 1;

#[repr(C)]
#[derive(Copy, Clone)]
struct Record {
    kind: i32,
    id: i32,
    parent: i32,
    flags: i32,
    data: [f64; 16],
}
unsafe extern "C" {
    fn cadex_hole_topology(
        bytes: *const u8,
        len: usize,
        frame: *const f64,
        context: *mut c_void,
        emit: unsafe extern "C" fn(*mut c_void, *const Record),
        error: *mut c_char,
        cap: usize,
    ) -> bool;
}
fn xyz(a: &[f64]) -> DVec3 {
    DVec3::new(a[0], a[1], a[2])
}
#[derive(Clone)]
struct Edge {
    id: i32,
    kind: i32,
    from: DVec3,
    center: DVec3,
    axis: DVec3,
    radius: f64,
    angle: f64,
    seam: bool,
}
#[derive(Default)]
struct Wire {
    outer: bool,
    edges: Vec<Edge>,
    outline: Vec<DVec3>,
    axis_hits: Vec<f64>,
}
struct Face {
    kind: i32,
    origin: DVec3,
    axis: DVec3,
    radius: f64,
    angle: f64,
    inward: bool,
    wires: Vec<Wire>,
}
pub(super) struct Topology {
    selected: i32,
    faces: BTreeMap<i32, Face>,
    owners: BTreeMap<i32, BTreeSet<i32>>,
    axis_hits: Vec<f64>,
}
#[derive(Clone)]
struct Ring {
    center: DVec3,
    radius: f64,
    edges: BTreeSet<i32>,
}
fn parallel(a: DVec3, b: DVec3) -> bool {
    a.cross(b).length() <= ANG
}
impl Ring {
    fn from_edges<'a>(edges: impl IntoIterator<Item = &'a Edge>, z: DVec3) -> Option<Self> {
        let mut used = BTreeSet::new();
        let mut base = None::<(DVec3, f64)>;
        let mut angle = 0.;
        for e in edges {
            if !used.insert(e.id) || e.kind != CIRCLE || !parallel(e.axis, z) {
                return None;
            }
            if let Some((p, r)) = base {
                if p.distance(e.center) > POS || (r - e.radius).abs() > POS {
                    return None;
                }
            } else {
                base = Some((e.center, e.radius));
            }
            angle += e.angle;
        }
        let (p, r) = base?;
        (r > POS && (angle - std::f64::consts::TAU).abs() < 1e-6).then_some(Self {
            center: p,
            radius: r,
            edges: used,
        })
    }
}
impl Face {
    fn coaxial(&self, ring: &Ring, z: DVec3) -> bool {
        matches!(self.kind, CYLINDER | CONE)
            && parallel(self.axis, z)
            && (self.origin - ring.center).cross(z).length() < POS
    }
    fn same_wall(&self, other: &Self) -> bool {
        if self.kind != other.kind
            || self.inward != other.inward
            || !parallel(self.axis, other.axis)
            || (self.origin - other.origin).cross(self.axis).length() > POS
        {
            return false;
        }
        if self.kind == CYLINDER {
            return (self.radius - other.radius).abs() <= POS;
        }
        let orientation = self.axis.dot(other.axis).signum();
        let slope = other.angle.tan() * orientation;
        let r = other.radius + (self.origin - other.origin).dot(self.axis) * slope;
        (slope - self.angle.tan()).abs() <= ANG && (self.radius - r).abs() <= POS
    }
}

struct Wall {
    faces: BTreeSet<i32>,
    start: Ring,
    end: Ring,
}
impl Topology {
    /// Two complete circular boundaries and uninterrupted material between them.
    fn complete_wall(&self, id: i32, origin: DVec3, axis: DVec3) -> Result<Wall> {
        let faces = self.wall_faces(id);
        let mut boundary = BTreeMap::new();
        for face in &faces {
            for edge in self.faces[face].wires.iter().flat_map(|w| &w.edges) {
                let owners = &self.owners[&edge.id];
                if edge.seam || (owners.len() > 1 && owners.is_subset(&faces)) {
                    continue;
                }
                ensure!(
                    edge.kind == CIRCLE
                        && parallel(edge.axis, axis)
                        && (edge.center - origin).cross(axis).length() <= POS,
                    "Interrupted cylindrical or conical wall"
                );
                boundary.insert(edge.id, edge);
            }
        }
        let first = boundary
            .values()
            .next()
            .context("Wall lacks end rims")?
            .center;
        let (first_edges, other_edges): (Vec<_>, Vec<_>) = boundary
            .into_values()
            .partition(|e| e.center.distance(first) <= POS);
        let a = Ring::from_edges(first_edges, axis)
            .context("Incomplete circular boundary of thread wall")?;
        let b = Ring::from_edges(other_edges, axis)
            .context("Incomplete far boundary of thread wall")?;
        let (start, end) = if (a.center - b.center).dot(axis) < 0. {
            (a, b)
        } else {
            (b, a)
        };
        Ok(Wall { faces, start, end })
    }
}

impl Topology {
    pub(super) fn load(solid: &Solid, point: DVec3, z: DVec3) -> Result<Self> {
        Self::query(solid, point, z, false)
    }
    fn query(solid: &Solid, point: DVec3, z: DVec3, axis_query: bool) -> Result<Self> {
        unsafe extern "C" fn append(ctx: *mut c_void, r: *const Record) {
            unsafe { (*ctx.cast::<Vec<Record>>()).push(*r) }
        }
        let bytes = crate::integrity::brep(solid)?;
        let frame = [
            point.x,
            point.y,
            point.z,
            z.x,
            z.y,
            z.z,
            if axis_query { 1. } else { 0. },
        ];
        let mut records = Vec::<Record>::new();
        let mut error = [0 as c_char; 512];
        let ok = unsafe {
            cadex_hole_topology(
                bytes.as_ptr(),
                bytes.len(),
                frame.as_ptr(),
                (&mut records as *mut Vec<Record>).cast(),
                append,
                error.as_mut_ptr(),
                error.len(),
            )
        };
        crate::integrity::native_result(ok, &error)?;
        let mut result = Self {
            selected: 0,
            faces: BTreeMap::new(),
            owners: BTreeMap::new(),
            axis_hits: Vec::new(),
        };
        let mut current = 0;
        for r in records {
            ensure!(
                r.data.iter().all(|x| x.is_finite()),
                "Nonfinite hole topology"
            );
            match r.kind {
                0 => result.selected = r.id,
                6 => result.axis_hits.push(r.data[0]),
                1 => {
                    current = r.id;
                    result.faces.insert(
                        current,
                        Face {
                            kind: r.flags,
                            origin: xyz(&r.data),
                            axis: xyz(&r.data[3..]),
                            radius: r.data[6],
                            angle: r.data[7],
                            inward: r.data[8] != 0.,
                            wires: Vec::new(),
                        },
                    );
                }
                2 => result
                    .faces
                    .get_mut(&current)
                    .context("Missing face")?
                    .wires
                    .push(Wire {
                        outer: r.flags != 0,
                        ..Default::default()
                    }),
                3 => {
                    result.owners.entry(r.id).or_default().insert(current);
                    result
                        .faces
                        .get_mut(&current)
                        .and_then(|f| f.wires.last_mut())
                        .context("Missing edge wire")?
                        .edges
                        .push(Edge {
                            id: r.id,
                            kind: r.flags,
                            from: xyz(&r.data),
                            center: xyz(&r.data[6..]),
                            axis: xyz(&r.data[9..]),
                            radius: r.data[12],
                            angle: r.data[13],
                            seam: r.data[14] != 0.,
                        });
                }
                4 => result
                    .faces
                    .get_mut(&current)
                    .and_then(|f| f.wires.last_mut())
                    .context("Missing contour")?
                    .outline
                    .push(xyz(&r.data)),
                5 => result
                    .faces
                    .get_mut(&current)
                    .and_then(|f| f.wires.last_mut())
                    .context("Missing centreline opening")?
                    .axis_hits
                    .push(r.data[0]),
                _ => anyhow::bail!("Unknown topology record"),
            }
        }
        ensure!(
            axis_query || result.faces.contains_key(&result.selected),
            "Missing selected face"
        );
        Ok(result)
    }

    pub(super) fn plane(&self) -> (DVec3, DVec3) {
        let f = &self.faces[&self.selected];
        (f.origin, f.axis)
    }

    pub(super) fn openings(&self, frame: &Frame) -> (Vec<Hole>, Vec<Opening>, Vec<Vec<[f64; 2]>>) {
        let face = &self.faces[&self.selected];
        let mut holes = Vec::new();
        let mut other = Vec::new();
        let mut outlines = Vec::new();
        let z = frame.z();
        for w in &face.wires {
            outlines.push(w.outline.iter().map(|p| frame.xy(*p)).collect());
            if w.outer {
                continue;
            }
            let Some(ring) = Ring::from_edges(&w.edges, z) else {
                other.push(Opening {
                    classification: "unrecognized_opening",
                    xy_mm: None,
                    diameter_mm: None,
                    reason: "Entry wire is not a complete circle normal to setup Z".into(),
                });
                continue;
            };
            let mut hole = Hole::at(&ring.center, ring.radius, frame);
            if w.axis_hits.iter().any(|d| *d < -POS)
                && self
                    .across(&ring, &BTreeSet::from([self.selected]))
                    .iter()
                    .any(|f| self.faces[f].inward)
            {
                other.push(Opening {
                    classification: "blocked_approach",
                    xy_mm: Some(hole.xy_mm),
                    diameter_mm: Some(hole.entry_diameter_mm),
                    reason: "Material intersects the opening centreline on the approach side"
                        .into(),
                });
                continue;
            }
            let result = self.trace(self.selected, ring, frame, &mut hole, &w.axis_hits);
            hole.classify_entry();
            match result {
                Ok(()) => holes.push(hole),
                Err((Some(classification), reason)) => other.push(Opening {
                    classification,
                    xy_mm: Some(hole.xy_mm),
                    diameter_mm: Some(hole.entry_diameter_mm),
                    reason,
                }),
                Err((None, reason)) => {
                    hole.termination = if reason.contains("interrupted") {
                        "interrupted"
                    } else {
                        "unknown"
                    };
                    hole.reason = Some(reason);
                    holes.push(hole);
                }
            }
        }
        holes.sort_by(|a, b| {
            // Quantize only the sorting key to keep a nominal row or column
            // stable through rigid transformations and STEP decimal roundoff.
            let key = |p: [f64; 2]| ((p[1] / POS).round() as i64, (p[0] / POS).round() as i64);
            key(a.xy_mm).cmp(&key(b.xy_mm))
        });
        for (i, h) in holes.iter_mut().enumerate() {
            h.label = format!("H{}", i + 1);
        }
        (holes, other, outlines)
    }

    fn across(&self, ring: &Ring, exclude: &BTreeSet<i32>) -> BTreeSet<i32> {
        ring.edges
            .iter()
            .flat_map(|e| self.owners[e].iter().copied())
            .filter(|f| !exclude.contains(f))
            .collect()
    }
    fn wall_faces(&self, start: i32) -> BTreeSet<i32> {
        let first = &self.faces[&start];
        let mut group = BTreeSet::from([start]);
        let mut todo = VecDeque::from([start]);
        while let Some(id) = todo.pop_front() {
            for edge in self.faces[&id].wires.iter().flat_map(|w| &w.edges) {
                for &f in &self.owners[&edge.id] {
                    if !group.contains(&f) && first.same_wall(&self.faces[&f]) {
                        group.insert(f);
                        todo.push_back(f);
                    }
                }
            }
        }
        group
    }
    fn trace(
        &self,
        entry_face: i32,
        mut ring: Ring,
        frame: &Frame,
        hole: &mut Hole,
        axis_hits: &[f64],
    ) -> std::result::Result<(), (Option<&'static str>, String)> {
        let z = frame.z();
        let entry = ring.center;
        let mut depth = 0.;
        let mut seen = BTreeSet::new();
        let mut departed = BTreeSet::from([entry_face]);
        let unknown = |s: &str| (None, s.to_owned());
        loop {
            let touching = self.across(&ring, &departed);
            let wall_id = *touching
                .first()
                .ok_or_else(|| unknown("Opening has no adjacent wall"))?;
            let wall = &self.faces[&wall_id];
            if !wall.coaxial(&ring, z) {
                return Err(unknown("Opening meets a noncoaxial or unsupported wall"));
            }
            if !wall.inward {
                if hole.stages.is_empty() {
                    return Err((
                        Some("external_boss"),
                        "Adjacent wall bounds solid material on its radial interior".into(),
                    ));
                }
                if self
                    .complete_wall(wall_id, entry, z)
                    .is_ok_and(|w| (w.end.center - entry).dot(z) >= -POS)
                {
                    return Err((
                        Some("annular_recess"),
                        "A concentric solid island reaches the opening plane".into(),
                    ));
                }
                return Err(unknown(
                    "Solid material occupies part of the region below the opening",
                ));
            }
            if hole.axis_world.is_none() {
                let axis = if wall.axis.dot(z) > 0. {
                    -wall.axis
                } else {
                    wall.axis
                };
                hole.axis_world = Some(axis.to_array());
                hole.entry = if wall.kind == CYLINDER {
                    "cylindrical"
                } else {
                    "conical"
                };
            }
            let group = self.wall_faces(wall_id);
            if !touching.is_subset(&group) || !group.is_disjoint(&seen) {
                return Err(unknown("Branching or repeated bore wall"));
            }
            seen.extend(group.iter().copied());
            let mut end_edges = BTreeMap::new();
            let mut apex = None;
            for id in &group {
                for e in self.faces[id].wires.iter().flat_map(|w| &w.edges) {
                    if ring.edges.contains(&e.id) || e.seam {
                        continue;
                    }
                    if e.kind < 0 {
                        apex = Some(e.from);
                        continue;
                    }
                    let owners = &self.owners[&e.id];
                    if owners.len() > 1 && owners.is_subset(&group) {
                        continue;
                    }
                    if e.kind != CIRCLE
                        || !parallel(e.axis, z)
                        || (e.center - entry).cross(z).length() > POS
                    {
                        return Err(unknown(
                            "Bore wall is interrupted by another cut or a nonplanar breakout",
                        ));
                    }
                    end_edges.insert(e.id, e);
                }
            }
            let (end, diameter, end_ring) = if let Some(next) =
                Ring::from_edges(end_edges.values().copied(), z)
            {
                (next.center, next.radius * 2., Some(next))
            } else if let Some(tip) = apex.filter(|_| end_edges.is_empty() && wall.kind == CONE) {
                (tip, 0., None)
            } else {
                return Err(unknown(
                    "Bore wall is interrupted or lacks a complete coaxial terminating rim",
                ));
            };
            let next_depth = (entry - end).dot(z);
            if next_depth <= depth + POS {
                return Err(unknown("Bore wall does not extend into the selected stock"));
            }
            hole.stages.push(Stage {
                geometry: if wall.kind == CONE {
                    "cone"
                } else {
                    "cylinder"
                },
                from_mm: depth,
                to_mm: next_depth,
                start_diameter_mm: ring.radius * 2.,
                end_diameter_mm: diameter,
                included_angle_deg: (wall.kind == CONE)
                    .then_some((wall.angle * 2.).to_degrees().abs()),
            });
            depth = next_depth;
            let Some(next) = end_ring else {
                hole.finish("blind_point", depth);
                return Ok(());
            };
            let after = self.across(&next, &group);
            let mut iter = after.iter();
            let id = *iter
                .next()
                .ok_or_else(|| unknown("Missing terminal face"))?;
            let target = &self.faces[&id];
            if matches!(target.kind, CYLINDER | CONE) {
                // A countersink joins its pilot directly across a circular rim.
                departed = group;
                ring = next;
                continue;
            }
            if iter.next().is_some() || target.kind != PLANE || !parallel(target.axis, z) {
                return Err(unknown(
                    "Bore is interrupted at an unsupported or oblique termination",
                ));
            }
            let boundary = target
                .wires
                .iter()
                .find(|w| w.edges.iter().map(|e| e.id).collect::<BTreeSet<_>>() == next.edges)
                .ok_or_else(|| unknown("Bore is interrupted at a partial terminating wire"))?;
            if !boundary.outer {
                if target.axis.dot(z) > 0. {
                    return Err(unknown("Exit face does not face away from entry"));
                }
                // From the smaller end of a counterbore, the rim is an inner
                // wire of its annular shoulder. Follow the larger coaxial wall
                // before deciding that the bore has actually left the part.
                let expanding = target
                    .wires
                    .iter()
                    .find(|w| w.outer)
                    .and_then(|w| Ring::from_edges(&w.edges, z))
                    .filter(|r| {
                        r.radius > next.radius + POS && (r.center - entry).cross(z).length() <= POS
                    })
                    .filter(|r| {
                        self.across(r, &BTreeSet::from([id]))
                            .iter()
                            .any(|f| self.faces[f].inward && self.faces[f].coaxial(r, z))
                    });
                if let Some(larger) = expanding {
                    if target.wires.len() != 2 {
                        return Err(unknown(
                            "Expanding shoulder is interrupted by additional openings",
                        ));
                    }
                    departed = BTreeSet::from([id]);
                    ring = larger;
                    continue;
                }
                if axis_hits.iter().any(|hit| *hit > depth + POS) {
                    return Err(unknown(
                        "Bore opens into a region interrupted by material farther down its centreline",
                    ));
                }
                hole.finish("through", depth);
                return Ok(());
            }
            if target.axis.dot(z) < 0. {
                return Err(unknown("Shoulder faces away from entry"));
            }
            let mut inner = target.wires.iter().filter(|w| !w.outer);
            let Some(opening) = inner.next() else {
                hole.finish("blind_flat", depth);
                return Ok(());
            };
            let next = Ring::from_edges(&opening.edges, z)
                .ok_or_else(|| unknown("Shoulder is interrupted by a noncircular opening"))?;
            if inner.next().is_some()
                || (next.center - entry).cross(z).length() > POS
                || next.radius >= ring.radius - POS
            {
                return Err(unknown(
                    "Shoulder is interrupted by offset or multiple openings",
                ));
            }
            departed = BTreeSet::from([id]);
            ring = next;
        }
    }
}
