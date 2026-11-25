use super::{Mark, Point, Result, Sheet, View};
use crate::kernel::Shape;
use crate::section::PrincipalCut;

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
        let cut = PrincipalCut::new(axis, at, axis == 1);
        let tool = cut.tool(bounds);
        let (u, v) = [(1, 2), (0, 2), (0, 1)][axis];
        let mut pieces = vec![];
        let mut faces = vec![];
        for (part, solid) in shape.0.iter().enumerate() {
            let common = cut.pieces(solid, &tool).map_err(|e| e.to_string())?;
            if common
                .iter()
                .any(|piece| piece.iter_face().any(|face| cut.lies_on_plane(&face)))
            {
                for region in cut.regions(solid).map_err(|e| e.to_string())? {
                    let mut lines = vec![];
                    for ring in region.rings {
                        for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                            lines.push([[a[u], a[v]], [b[u], b[v]]]);
                        }
                    }
                    faces.push((part, lines));
                }
            }
            pieces.extend(common);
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

#[cfg(test)]
mod tests {
    use super::*;
    use cadrum::{DVec3, Solid};

    #[test]
    fn hatch_loops_exclude_original_shelf_and_mating_faces() {
        let stock = Solid::cube(DVec3::ZERO, DVec3::new(20., 10., 4.));
        let upper = Solid::cube(DVec3::new(10., 0., 4.), DVec3::new(20., 10., 8.));
        let stepped = Shape((&stock + &upper).build_vec().unwrap());
        let section = Section::cut(&stepped, 2, 4.).unwrap();
        assert_eq!(section.faces.len(), 1);
        let points: Vec<_> = section.faces[0].1.iter().flatten().collect();
        assert!(
            points
                .iter()
                .all(|p| p[0] >= 10. - 1e-8 && p[0] <= 20. + 1e-8)
        );
        assert!(points.iter().any(|p| (p[0] - 10.).abs() < 1e-8));
        assert!(points.iter().any(|p| (p[0] - 20.).abs() < 1e-8));
        let separate = Shape(vec![stock, upper]);
        assert_eq!(
            Section::cut(&separate, 2, 4.).err().unwrap(),
            "Section plane cuts no solid material"
        );
    }
}
