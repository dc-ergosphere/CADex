//! A web bounded by four tangent lines and independent constant-radius edge bends.
mod dxf;
mod pierce;
use crate::parts::{coords, geometric_number, geometric_value};
use anyhow::{Context, Result, ensure};
use cadrum::{DVec2, DVec3, Edge, Solid};
pub(super) use dxf::write_entities;
use pierce::Pierce;
use serde_json::{Value, json};

const EPS: f64 = 1e-7;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    YMin,
    XMax,
    YMax,
    XMin,
}

impl Side {
    const CCW: [Self; 4] = [Self::YMin, Self::XMax, Self::YMax, Self::XMin];

    fn name(self) -> &'static str {
        match self {
            Self::XMin => "x_min",
            Self::XMax => "x_max",
            Self::YMin => "y_min",
            Self::YMax => "y_max",
        }
    }
    fn parse(v: &Value) -> Result<Self> {
        Self::CCW
            .into_iter()
            .find(|s| v == s.name())
            .context("expected edge x_min, x_max, y_min or y_max")
    }
    fn u(self) -> DVec2 {
        match self {
            Self::XMin | Self::XMax => DVec2::Y,
            Self::YMin | Self::YMax => DVec2::X,
        }
    }
    fn outward(self) -> DVec2 {
        match self {
            Self::YMin => DVec2::NEG_Y,
            Self::XMax => DVec2::X,
            Self::YMax => DVec2::Y,
            Self::XMin => DVec2::NEG_X,
        }
    }
    fn start(self, web: DVec2) -> DVec2 {
        self.outward().max(DVec2::ZERO) * web
    }
    fn point(self, web: DVec2, u: f64, out: f64) -> DVec2 {
        self.start(web) + u * self.u() + out * self.outward()
    }
}

struct Flange {
    side: Side,
    leg: f64,
    angle: f64,
    radius: f64,
    k: f64,
}

impl Flange {
    fn allowance(&self, t: f64) -> f64 {
        self.angle.to_radians().abs() * (self.radius + self.k * t)
    }

    /// Section in outward/vertical coordinates. Positive rotation raises the flange.
    /// h is distance from the geometric mid-plane along its rotated +Z normal.
    fn section_point(&self, t: f64, fraction: f64, straight: f64, h: f64) -> DVec2 {
        let phi = self.angle.to_radians() * fraction;
        let (s, c) = phi.sin_cos();
        let sign = self.angle.signum();
        let mid_radius = self.radius + 0.5 * t;
        DVec2::new(mid_radius * s.abs(), 0.5 * t + sign * mid_radius * (1. - c))
            + straight * DVec2::new(c, s)
            + h * DVec2::new(-s, c)
    }
    fn formed(&self, web: DVec2, t: f64, u: f64, v: f64, h: f64) -> DVec3 {
        let rz = self.section_point(t, 1., v, h);
        self.side.point(web, u, rz.x).extend(rz.y)
    }
    fn shape(&self, web: DVec2, t: f64, relief: f64) -> Result<Solid> {
        let point = |f, v, h| {
            let rz = self.section_point(t, f, v, h);
            self.side.point(web, relief, rz.x).extend(rz.y)
        };
        let (lo, hi) = (-0.5 * t, 0.5 * t);
        let edges = [
            Edge::arc_3pts(point(0., 0., lo), point(0.5, 0., lo), point(1., 0., lo))?,
            Edge::line(point(1., 0., lo), point(1., self.leg, lo))?,
            Edge::line(point(1., self.leg, lo), point(1., self.leg, hi))?,
            Edge::line(point(1., self.leg, hi), point(1., 0., hi))?,
            Edge::arc_3pts(point(1., 0., hi), point(0.5, 0., hi), point(0., 0., hi))?,
            Edge::line(point(0., 0., hi), point(0., 0., lo))?,
        ];
        Ok(Solid::extrude(
            &edges,
            self.side.u().extend(0.) * (self.side.u().dot(web) - 2. * relief),
        )?)
    }
}

pub(super) struct Tray {
    web: DVec2,
    t: f64,
    relief: f64,
    origin: DVec3,
    flanges: Vec<Flange>,
    punches: Vec<Pierce>,
}

fn keys(v: &Value, allowed: &[&str]) -> Result<()> {
    for key in v.as_object().context("expected an object")?.keys() {
        ensure!(allowed.contains(&key.as_str()), "unexpected field {key}");
    }
    Ok(())
}

impl Tray {
    pub(super) fn parse(v: &Value, params: &Value) -> Result<Self> {
        let n = |v: &Value| geometric_value(v, params);
        let web = DVec2::from_array(coords(&v["web"], params)?);
        let t = n(&v["thickness"])?;
        let relief = n(&v["corner_relief"])?;
        ensure!(
            t > EPS && relief >= t,
            "thickness must be positive and corner_relief at least one thickness"
        );
        ensure!(web.min_element() > EPS, "web dimensions must be positive");
        let origin = v
            .get("origin")
            .map(|o| coords(o, params).map(DVec3::from_array))
            .transpose()?
            .unwrap_or_default();
        let list = v["flanges"]
            .as_array()
            .context("flanges must be an array")?;
        ensure!(
            (1..=4).contains(&list.len()),
            "a tray needs one to four flanges"
        );
        let mut flanges = Vec::<Flange>::new();
        for item in list {
            keys(item, &["edge", "leg", "angle", "inner_radius", "k_factor"])?;
            let side = Side::parse(&item["edge"])?;
            ensure!(
                !flanges.iter().any(|f| f.side == side),
                "duplicate flange on {}",
                side.name()
            );
            let leg = n(&item["leg"])?;
            let angle = n(&item["angle"])?;
            let radius = n(item.get("inner_radius").unwrap_or(&v["inner_radius"]))?;
            let k = n(item.get("k_factor").unwrap_or(&v["k_factor"]))?;
            ensure!(
                leg >= t,
                "{} tangent leg must be at least one thickness",
                side.name()
            );
            ensure!(
                angle.abs() > 1e-4 && angle.abs() <= 135.,
                "{} needs a nonzero bend angle up to 135 degrees",
                side.name()
            );
            ensure!(
                radius > EPS && (0. ..=1.).contains(&k),
                "{} requires positive inside radius and K in [0,1]",
                side.name()
            );
            let flange = Flange {
                side,
                leg,
                angle,
                radius,
                k,
            };
            // Bound all derived geometry before passing coordinates to the native kernel.
            let reach = radius * 2. + t * 2. + leg + flange.allowance(t) + web.max_element();
            for value in origin.to_array() {
                geometric_number(value.abs() + reach)?;
            }
            flanges.push(flange);
        }
        let mut tray = Self {
            web,
            t,
            relief,
            origin,
            flanges,
            punches: Vec::new(),
        };
        for (i, side) in Side::CCW.into_iter().enumerate() {
            let trimmed = u8::from(tray.relieved(i)) + u8::from(tray.relieved((i + 1) % 4));
            ensure!(
                side.u().dot(web) > f64::from(trimmed) * relief + EPS,
                "{} web edge is too short for its corner reliefs",
                side.name()
            );
        }
        if let Some(items) = v.get("punches") {
            for (i, item) in items
                .as_array()
                .context("punches must be an array")?
                .iter()
                .enumerate()
            {
                let punch = Pierce::parse(item, params, &tray)
                    .with_context(|| format!("punch {}", i + 1))?;
                tray.punches.push(punch);
            }
        }
        Ok(tray)
    }

    fn flange(&self, side: Side) -> Option<&Flange> {
        self.flanges.iter().find(|f| f.side == side)
    }

    fn corners(&self) -> [DVec2; 4] {
        [
            DVec2::ZERO,
            DVec2::X * self.web.x,
            self.web,
            DVec2::Y * self.web.y,
        ]
    }

    fn relieved(&self, i: usize) -> bool {
        self.flange(Side::CCW[i]).is_some() || self.flange(Side::CCW[(i + 3) % 4]).is_some()
    }
    fn inset_corner(&self, c: DVec2) -> DVec2 {
        (c * 2. - self.web).signum() * -self.relief + c
    }

    /// The corner profile cuts into the web only at endpoints of a formed edge.
    fn outline(&self, develop: bool) -> Vec<DVec2> {
        let corners = self.corners();
        let mut points = Vec::new();
        let mut add = |p| {
            if points.last() != Some(&p) {
                points.push(p);
            }
        };
        for (i, side) in Side::CCW.into_iter().enumerate() {
            let j = (i + 1) % 4;
            let (a, b) = (corners[i], corners[j]);
            let tangent = (b - a).normalize();
            let depth = self
                .flange(side)
                .filter(|_| develop)
                .map_or(0., |f| f.leg + f.allowance(self.t));
            if self.relieved(i) {
                add(self.inset_corner(a));
            }
            let trim_a = if self.relieved(i) { self.relief } else { 0. };
            let trim_b = if self.relieved(j) { self.relief } else { 0. };
            add(a + tangent * trim_a + side.outward() * depth);
            add(b - tangent * trim_b + side.outward() * depth);
        }
        if points.first() == points.last() {
            points.pop();
        }
        points
    }

    pub(super) fn shape(&self) -> Result<Solid> {
        let web = self.outline(false);
        let edges = web
            .iter()
            .zip(web.iter().cycle().skip(1))
            .map(|(a, b)| Edge::line(a.extend(0.), b.extend(0.)))
            .collect::<Result<Vec<_>, _>>()?;
        let mut solid = Solid::extrude(&edges, DVec3::Z * self.t)?;
        let mut sides = Vec::<(Side, Solid)>::new();
        for f in &self.flanges {
            let flange = f
                .shape(self.web, self.t, self.relief)
                .with_context(|| format!("forming {}", f.side.name()))?;
            for (side, other) in &sides {
                let distance = crate::integrity::clearance(&flange, other)?.0;
                ensure!(
                    distance > EPS,
                    "formed flanges {} and {} touch or overlap",
                    side.name(),
                    f.side.name()
                );
            }
            solid = (&solid + &flange)
                .build()
                .with_context(|| format!("joining {} to web", f.side.name()))?;
            sides.push((f.side, flange));
        }
        for punch in &self.punches {
            solid = (&solid - &punch.tool(self)?).build()?;
        }
        Ok(solid.translate(self.origin))
    }

    pub(super) fn report(&self, part: &Value, feature: &str) -> Value {
        let cut = self.outline(true);
        let lo = cut.iter().copied().reduce(DVec2::min).unwrap();
        let hi = cut.iter().copied().reduce(DVec2::max).unwrap();
        let gross = 0.5
            * cut
                .iter()
                .zip(cut.iter().cycle().skip(1))
                .map(|(a, b)| a.perp_dot(*b))
                .sum::<f64>();
        let mut bends = Vec::new();
        for (i, f) in self.flanges.iter().enumerate() {
            let ba = f.allowance(self.t);
            let (sin, cos) = f.angle.to_radians().sin_cos();
            let terminal_v = f.side.outward().extend(0.) * cos + DVec3::Z * sin;
            let span = f.side.u().dot(self.web) - 2. * self.relief;
            let endpoints = |offset| {
                [
                    f.side.point(self.web, self.relief, offset).to_array(),
                    f.side
                        .point(self.web, self.relief + span, offset)
                        .to_array(),
                ]
            };
            bends.push(json!({
                "bend": i + 1,
                "edge": f.side.name(),
                "direction": if f.angle > 0. { "UP" } else { "DOWN" },
                "angle_deg": f.angle,
                "inner_radius_mm": f.radius,
                "outer_radius_mm": f.radius + self.t,
                "k_factor": f.k,
                "leg_mm": f.leg,
                "bend_length_mm": span,
                "bend_allowance_mm": ba,
                "u_axis": f.side.u().extend(0.).to_array(),
                "outward_web_axis": f.side.outward().extend(0.).to_array(),
                "formed_v_axis": terminal_v.to_array(),
                "web_tangent_mm": endpoints(0.),
                "line_mm": endpoints(0.5 * ba),
                "flange_tangent_mm": endpoints(ba),
            }));
        }
        let perimeter = cut
            .iter()
            .zip(cut.iter().cycle().skip(1))
            .map(|(a, b)| a.distance(*b))
            .sum::<f64>();
        let relief_corners: Vec<_> = self
            .corners()
            .into_iter()
            .enumerate()
            .filter(|(i, _)| self.relieved(*i))
            .map(|(_, corner)| corner.to_array())
            .collect();
        json!({
            "part": part["id"],
            "feature": feature,
            "kind": "flanged_tray",
            "web_tangent_size_mm": self.web.to_array(),
            "thickness_mm": self.t,
            "corner_relief_mm": self.relief,
            "relieved_web_corners_mm": relief_corners,
            "length_mm": hi.x - lo.x,
            "width_mm": hi.y - lo.y,
            "flat_bounds_mm": [lo.to_array(), hi.to_array()],
            "cut_outline_mm": cut.iter().map(|p| p.to_array()).collect::<Vec<_>>(),
            "gross_blank_area_mm2": gross,
            "blank_area_mm2": gross - self.punches.iter().map(Pierce::area).sum::<f64>(),
            "cut_length_mm": perimeter + self.punches.iter().map(Pierce::perimeter).sum::<f64>(),
            "flat_frame": "Origin at minimum X/Y of the untrimmed web; positive Z is the marked face. UP bends toward +Z.",
            "punch_frame": "Web (u,v) = (X,Y). Flange u follows increasing X or Y from the untrimmed minimum coordinate; v runs from the completed bend tangent toward the free edge.",
            "formed_origin_mm": self.origin.to_array(),
            "bends": bends,
            "punches": self.punches.iter().map(|p| p.report(self)).collect::<Vec<_>>(),
        })
    }
}
