use super::{Mark, Point, Result, Sheet, View};
use crate::kernel::Shape;
use cadrum::{DVec3, Solid, SurfaceKind, Tessellation};

pub(super) struct Section {
    axis: usize,
    pub(super) at: f64,
    pub body: Shape,
    faces: Vec<(usize, Vec<[Point; 2]>)>,
}

impl Section {
    pub fn view(&self) -> &'static str {
        ["right", "front", "top"][self.axis]
    }

    pub fn cut(shape: &Shape, axis: usize, at: f64) -> Result<Self> {
        let bounds = shape.bounds();
        if !at.is_finite() || at <= bounds[axis] + 1e-7 || at >= bounds[axis + 3] - 1e-7 {
            return Err("Section plane must lie strictly inside the solid extent".into());
        }
        let mut low = DVec3::new(bounds[0], bounds[1], bounds[2]) - DVec3::ONE;
        let mut high = DVec3::new(bounds[3], bounds[4], bounds[5]) + DVec3::ONE;
        if axis == 1 {
            low[axis] = at;
        } else {
            high[axis] = at;
        }
        let tool = Solid::cube(low, high);
        let (u, v) = [(1, 2), (0, 2), (0, 1)][axis];
        let tess = Tessellation {
            deflection_linear: 0.01,
            deflection_angular: 0.08,
            relative_linear: false,
        };
        let mut pieces = vec![];
        let mut faces = vec![];
        for (part, solid) in shape.0.iter().enumerate() {
            let common = (solid * &tool).build_vec().map_err(|e| e.to_string())?;
            for chunk in common {
                for face in chunk.iter_face() {
                    let Some(s) = face.surface() else { continue };
                    if !matches!(s.kind, SurfaceKind::Plane)
                        || s.axis_z[axis].abs() < 1. - 1e-10
                        || (s.origin[axis] - at).abs() > 1e-6
                    {
                        continue;
                    }
                    // Coincident pre-existing planar faces on the kept side are visible and
                    // must not receive a material hatch. Only faces from the clip survive.
                    if solid.iter_face().any(|f| f.id() == face.id()) {
                        continue;
                    }
                    let mut lines = Vec::new();
                    for edge in face.iter_edge() {
                        let p = edge.approximation_segments(tess);
                        for seg in p.windows(2) {
                            lines.push([[seg[0][u], seg[0][v]], [seg[1][u], seg[1][v]]]);
                        }
                    }
                    if !lines.is_empty() {
                        faces.push((part, lines));
                    }
                }
                pieces.push(chunk);
            }
        }
        if faces.is_empty() {
            return Err("Section plane cuts no solid material".into());
        }
        Ok(Self {
            axis,
            at,
            body: Shape(pieces),
            faces,
        })
    }

    pub fn indicate(&self, view: &View, sheet: &mut Sheet, bounds: [f64; 4]) {
        let parent = if self.axis == 2 { "front" } else { "top" };
        if view.name != parent {
            return;
        }
        let [a, b, c, d] = bounds;
        let vertical = self.axis == 0;
        let (mut first, mut last) = if vertical {
            (view.point([self.at, d]), view.point([self.at, b]))
        } else {
            (view.point([a, self.at]), view.point([c, self.at]))
        };
        let along = usize::from(vertical);
        first[along] -= 3.;
        last[along] += 3.;
        sheet.marks.push(Mark::Line(vec![first, last], 0.25, true));
        let normal = 1 - along;
        let dir = if self.axis == 2 { 1. } else { -1. };
        for end in [first, last] {
            let mut tip = end;
            tip[normal] += 3. * dir;
            let mut tail = end;
            tail[normal] -= 4. * dir;
            sheet.line(tail, tip, 0.35);
            sheet.arrow(tip, normal, -dir);
            let mut label = tip;
            label[normal] += 1.5 * dir;
            if normal == 0 {
                label[0] -= 2.5;
            } else if dir > 0. {
                label[1] += 2.5;
            }
            sheet.text(label, 3., "A");
        }
    }

    pub fn hatch(&self, view: &View, sheet: &mut Sheet) -> Result<()> {
        for (index, face) in &self.faces {
            let slope = if index % 2 == 0 { 1. } else { -1. };
            let segs: Vec<_> = face
                .iter()
                .map(|s| [view.point(s[0]), view.point(s[1])])
                .collect();
            let min = segs
                .iter()
                .flatten()
                .map(|p| p[1] - slope * p[0])
                .fold(f64::INFINITY, f64::min);
            let max = segs
                .iter()
                .flatten()
                .map(|p| p[1] - slope * p[0])
                .fold(f64::NEG_INFINITY, f64::max);
            // Intersect y = slope*x + k with all loops of the cut face; alternating
            // intervals leave internal voids blank. Half-open edges count shared vertices once.
            let spacing = 3.5;
            let mut k = (min / spacing).floor() * spacing + spacing * 0.37;
            while k <= max {
                let mut crossing = vec![];
                for [a, b] in &segs {
                    let da = a[1] - slope * a[0] - k;
                    let db = b[1] - slope * b[0] - k;
                    if (da > 0.) != (db > 0.) {
                        crossing.push(a[0] + (b[0] - a[0]) * da / (da - db));
                    }
                }
                crossing.sort_by(f64::total_cmp);
                if crossing.len() % 2 != 0 {
                    return Err("Section face has an open projected boundary".into());
                }
                for ends in crossing.chunks_exact(2) {
                    sheet.line(
                        [ends[0], slope * ends[0] + k],
                        [ends[1], slope * ends[1] + k],
                        0.15,
                    );
                }
                k += spacing;
            }
        }
        Ok(())
    }
}
