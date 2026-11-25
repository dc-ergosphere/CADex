use super::{EPS, Side, Tray, keys};
use crate::parts::{coords, geometric_value};
use anyhow::{Context, Result, bail, ensure};
use cadrum::{DVec2, DVec3, Edge, Solid};
use serde_json::{Value, json};

pub(super) struct Pierce {
    face: Option<Side>,
    center: DVec2,
    radius: f64,
    half_segment: f64,
    along: DVec2,
}

// Circle centres and the straight centre lines of our orthogonal slots are
// axis-aligned segments. Their AABB distance is their exact segment distance.
fn gap(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> f64 {
    (a.min(b) - c.max(d))
        .max(c.min(d) - a.max(b))
        .max(DVec2::ZERO)
        .length()
}

impl Pierce {
    pub(super) fn parse(v: &Value, params: &Value, tray: &Tray) -> Result<Self> {
        keys(v, &["face", "center", "diameter", "slot", "along"])?;
        let face = if v["face"] == "web" {
            None
        } else {
            Some(Side::parse(&v["face"])?)
        };
        let center = DVec2::from_array(coords(&v["center"], params)?);
        let (radius, half_segment, along) = match (v.get("diameter"), v.get("slot")) {
            (Some(d), None) => {
                ensure!(v.get("along").is_none(), "along belongs to an obround slot");
                (0.5 * geometric_value(d, params)?, 0., DVec2::X)
            }
            (None, Some(slot)) => {
                let [l, w] = coords(slot, params)?;
                ensure!(l > w + EPS, "slot overall length must exceed its width");
                let direction = match v["along"].as_str() {
                    Some("u") => DVec2::X,
                    Some("v") => DVec2::Y,
                    _ => bail!("slot along must be u or v"),
                };
                (0.5 * w, 0.5 * (l - w), direction)
            }
            _ => bail!("specify one diameter or [length,width] slot"),
        };
        ensure!(radius > EPS, "piercing width must be positive");
        let punch = Self {
            face,
            center,
            radius,
            half_segment,
            along,
        };
        let (a, b) = punch.ends();
        let (lo, hi) = if let Some(side) = face {
            let flange = tray
                .flange(side)
                .with_context(|| format!("flange {} is absent", side.name()))?;
            (
                DVec2::new(tray.relief, 0.),
                DVec2::new(side.u().dot(tray.web) - tray.relief, flange.leg),
            )
        } else {
            (DVec2::ZERO, tray.web)
        };
        ensure!(
            (a.min(b) - lo).min_element() > radius + EPS
                && (hi - a.max(b)).min_element() > radius + EPS,
            "piercing crosses a free edge or bend tangent"
        );
        if face.is_none() {
            for (i, c) in tray
                .corners()
                .into_iter()
                .enumerate()
                .filter(|(i, _)| tray.relieved(*i))
            {
                ensure!(
                    gap(a, b, c, tray.inset_corner(c)) > radius + EPS,
                    "piercing intersects web corner relief {}",
                    i + 1
                );
            }
        }
        for (i, other) in tray
            .punches
            .iter()
            .enumerate()
            .filter(|(_, p)| p.face == face)
        {
            let (c, d) = other.ends();
            ensure!(
                gap(a, b, c, d) > radius + other.radius + EPS,
                "piercing overlaps punch {}",
                i + 1
            );
        }
        Ok(punch)
    }
    fn ends(&self) -> (DVec2, DVec2) {
        let half = self.half_segment * self.along;
        (self.center - half, self.center + half)
    }
    pub(super) fn area(&self) -> f64 {
        std::f64::consts::PI * self.radius * self.radius + 4. * self.radius * self.half_segment
    }
    pub(super) fn perimeter(&self) -> f64 {
        std::f64::consts::TAU * self.radius + 4. * self.half_segment
    }

    fn formed(&self, tray: &Tray, uv: DVec2, h: f64) -> DVec3 {
        match self.face {
            Some(side) => tray
                .flange(side)
                .unwrap()
                .formed(tray.web, tray.t, uv.x, uv.y, h),
            None => uv.extend(0.5 * tray.t + h),
        }
    }
    fn flat(&self, tray: &Tray, uv: DVec2) -> DVec2 {
        match self.face {
            Some(side) => side.point(
                tray.web,
                uv.x,
                tray.flange(side).unwrap().allowance(tray.t) + uv.y,
            ),
            None => uv,
        }
    }
    pub(super) fn tool(&self, tray: &Tray) -> Result<Solid> {
        let half = 0.5 * tray.t;
        let start = self.formed(tray, self.center, -half);
        let axis = self.formed(tray, self.center, half) - start;
        if self.half_segment == 0. {
            return Ok(Solid::cylinder(self.radius, axis).translate(start));
        }
        let (a, b) = self.ends();
        let n = self.radius * self.along.perp();
        let t = self.radius * self.along;
        let p = |uv| self.formed(tray, uv, -half);
        let edges = [
            Edge::line(p(a - n), p(b - n))?,
            Edge::arc_3pts(p(b - n), p(b + t), p(b + n))?,
            Edge::line(p(b + n), p(a + n))?,
            Edge::arc_3pts(p(a + n), p(a - t), p(a - n))?,
        ];
        Ok(Solid::extrude(&edges, axis)?)
    }
    pub(super) fn report(&self, tray: &Tray) -> Value {
        let (a, b) = self.ends();
        let uv = b + self.radius * self.along;
        let flat = self.flat(tray, self.center);
        let mut v = json!({
            "face": self.face.map_or("web", Side::name),
            "face_center_uv_mm": self.center.to_array(),
            "x_mm": flat.x,
            "y_mm": flat.y,
            "cut_area_mm2": self.area(),
            "cut_length_mm": self.perimeter(),
            "flat_boundary_witness_mm": self.flat(tray, uv).to_array(),
            "formed_marked_rim_witness_mm": (tray.origin + self.formed(tray, uv, 0.5 * tray.t)).to_array(),
            "formed_mid_center_mm": (tray.origin + self.formed(tray, self.center, 0.)).to_array(),
        });
        if self.half_segment == 0. {
            v["diameter_mm"] = json!(2. * self.radius);
        } else {
            v["slot_mm"] = json!([2. * (self.half_segment + self.radius), 2. * self.radius]);
            v["flat_slot_centres_mm"] =
                json!([self.flat(tray, a).to_array(), self.flat(tray, b).to_array()]);
        }
        v
    }
}
