use super::{Body, Contour, Frame, native};
use anyhow::{Context, Result, ensure};
use cadrum::{DVec2, DVec3, Face, Solid, SurfaceKind};
use std::str::FromStr;

/// Axis-aligned, model-space section shared by the drawing, capture and browser commands.
#[derive(Clone, Copy, Debug)]
pub struct PrincipalCut {
    pub(crate) axis: usize,
    pub(crate) at: f64,
    higher: bool,
}

/// Native area and the display polylines of one connected material region.
pub(crate) struct MaterialRegion {
    pub(crate) area: f64,
    pub(crate) rings: Vec<Vec<DVec3>>,
}

fn append_arc(
    points: &mut Vec<DVec2>,
    center: DVec2,
    arm: DVec2,
    sweep: f64,
    chord: f64,
) -> Result<()> {
    // Maximum sagitta is 2 R sin²(step/4). This form stays accurate for
    // large radii. Keep short quarter-rounds recognizable at coarse scales.
    let step = (4. * (chord / (2. * arm.length())).sqrt().min(1.).asin()).min(0.12);
    let count = (sweep.abs() / step).ceil().max(1.);
    ensure!(
        count <= 131072.,
        "Section arc exceeds the display sampling limit"
    );
    for i in 0..count as usize {
        let (s, c) = (sweep * i as f64 / count).sin_cos();
        points.push(center + arm * c + arm.perp() * s);
    }
    Ok(())
}

fn ring_points(wire: Contour, chord: f64) -> Result<Vec<DVec2>> {
    let mut points = Vec::new();
    if let Some((center, r)) = wire.circle {
        append_arc(
            &mut points,
            center,
            DVec2::new(r, 0.),
            std::f64::consts::TAU,
            chord,
        )?;
        return Ok(points);
    }
    // Each edge contributes its start. Its end is the next edge's start.
    for segment in wire.segments {
        let b = segment.bulge;
        let delta = segment.to - segment.from;
        if b == 0. || (b.abs() <= 1. && 0.5 * b.abs() * delta.length() <= chord) {
            points.push(segment.from);
            continue;
        }
        let center = segment.from + delta * 0.5 + delta.perp() * ((1. - b * b) / (4. * b));
        append_arc(
            &mut points,
            center,
            segment.from - center,
            4. * b.atan(),
            chord,
        )?;
    }
    Ok(points)
}

impl FromStr for PrincipalCut {
    type Err = anyhow::Error;
    fn from_str(input: &str) -> Result<Self> {
        let (key, value) = input
            .split_once('=')
            .context("Use X=MM, Y=MM or Z=MM for a section")?;
        let axis = ["x", "y", "z"]
            .iter()
            .position(|s| key.eq_ignore_ascii_case(s))
            .context("Section axis must be X, Y or Z")?;
        let at = crate::parts::geometric_number(
            value
                .parse()
                .context("Invalid section coordinate in millimetres")?,
        )?;
        Ok(Self::new(axis, at, false))
    }
}

impl PrincipalCut {
    pub(crate) fn new(axis: usize, at: f64, higher: bool) -> Self {
        Self { axis, at, higher }
    }
    pub fn keep_higher(mut self, higher: bool) -> Self {
        self.higher = higher;
        self
    }
    pub(crate) fn axis_name(self) -> &'static str {
        ["x", "y", "z"][self.axis]
    }
    pub(crate) fn side(self) -> &'static str {
        if self.higher { "higher" } else { "lower" }
    }
    pub(crate) fn validate(self, bounds: [f64; 6]) -> Result<()> {
        let (low, high) = (bounds[self.axis], bounds[self.axis + 3]);
        ensure!(
            self.at >= low && self.at <= high,
            "Section {}={} mm is outside the object extent [{}, {}] mm",
            self.axis_name(),
            self.at,
            low,
            high
        );
        Ok(())
    }
    pub(crate) fn tool(self, bounds: [f64; 6]) -> Solid {
        let mut low = DVec3::new(bounds[0], bounds[1], bounds[2]) - DVec3::ONE;
        let mut high = DVec3::new(bounds[3], bounds[4], bounds[5]) + DVec3::ONE;
        if self.higher {
            low[self.axis] = self.at;
        } else {
            high[self.axis] = self.at;
        }
        Solid::cube(low, high)
    }
    pub(crate) fn pieces(self, solid: &Solid, tool: &Solid) -> Result<Vec<Solid>> {
        // Entirely retained bodies keep their original geometry. Only the
        // ambiguous boundary band and straddling bodies need the Boolean.
        let [low, high] = crate::integrity::optimal_bounds(solid)?;
        let (a, b) = (low[self.axis], high[self.axis]);
        if (self.higher && a >= self.at) || (!self.higher && b <= self.at) {
            return Ok(vec![solid.clone()]);
        }
        if (self.higher && b <= self.at) || (!self.higher && a >= self.at) {
            return Ok(vec![]);
        }
        (solid * tool)
            .build_vec()
            .map_err(|e| anyhow::anyhow!("{e}"))
    }
    pub(crate) fn lies_on_plane(self, face: &Face) -> bool {
        face.surface().is_some_and(|s| {
            matches!(s.kind, SurfaceKind::Plane)
                && s.axis_z[self.axis].abs() >= 1. - 1e-10
                && (s.origin[self.axis] - self.at).abs() <= 1e-6
        })
    }

    pub(crate) fn regions(self, solid: &Solid) -> Result<Vec<MaterialRegion>> {
        let axis = [DVec3::X, DVec3::Y, DVec3::Z][self.axis];
        let frame = Frame::new((axis * self.at).to_array(), axis.to_array(), None)?;
        let input = Body {
            path: "section".into(),
            part: String::new(),
            index: 0,
            solid: solid.clone(),
        };
        let chord = 0.01;
        let cut = native(&[input], &frame, chord)?
            .into_iter()
            .next()
            .context("Missing section body")?;
        cut.regions
            .into_iter()
            .map(|region| {
                let rings = region
                    .loops
                    .into_iter()
                    .map(|wire| {
                        Ok(ring_points(wire, chord)?
                            .into_iter()
                            .map(|p| frame.origin + frame.x * p.x + frame.y * p.y)
                            .collect())
                    })
                    .collect::<Result<_>>()?;
                Ok(MaterialRegion {
                    area: region.area,
                    rings,
                })
            })
            .collect()
    }
}
