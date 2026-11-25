//! Developed rectangular trays and constant-width sheet strips.
mod tray;
use crate::parts::geometric_value;
use anyhow::{Context, Result, ensure};
use cadrum::{DVec2, DVec3, Edge, Face, Solid, Surface, SurfaceKind};
use dxf::entities::{Circle, Entity, EntityType, Line, LwPolyline, Text};
use dxf::enums::{AcadVersion, DrawingUnits, Units};
use dxf::tables::Layer;
use dxf::{Color, Drawing, LwPolylineVertex, Point};
use serde_json::{Value, json};
use std::io::Write;

struct Bend {
    angle: f64,
    radius: f64,
    k: f64,
}
struct Punch {
    leg: usize,
    along: f64,
    across: f64,
    radius: f64,
}
struct Strip {
    width: f64,
    t: f64,
    legs: Vec<f64>,
    bends: Vec<Bend>,
    origin: DVec3,
    punches: Vec<Punch>,
}

impl Strip {
    fn parse(f: &Value, params: &Value) -> Result<Self> {
        let n = |v: &Value| geometric_value(v, params);
        let width = n(&f["width"])?;
        let t = n(&f["thickness"])?;
        ensure!(
            width > 1e-7 && t > 1e-7,
            "strip width and thickness must be positive"
        );
        let legs = f["legs"]
            .as_array()
            .context("expected tangent-to-tangent straight leg lengths")?
            .iter()
            .map(n)
            .collect::<Result<Vec<_>>>()?;
        ensure!(
            !legs.is_empty() && legs.iter().all(|s| *s > 1e-7),
            "all straight legs must have positive length"
        );
        let input = f["bends"].as_array().context("expected bend list")?;
        ensure!(
            input.len() + 1 == legs.len(),
            "expected one bend between successive legs"
        );
        let mut bends = Vec::new();
        for (i, b) in input.iter().enumerate() {
            if let Some(fields) = b.as_object() {
                for key in fields.keys() {
                    ensure!(
                        matches!(key.as_str(), "angle" | "inner_radius" | "k_factor"),
                        "unknown bend field {key}"
                    );
                }
            }
            let angle = n(if b.is_object() { &b["angle"] } else { b })?;
            let radius = n(b.get("inner_radius").unwrap_or(&f["inner_radius"]))?;
            let k = n(b.get("k_factor").unwrap_or(&f["k_factor"]))?;
            ensure!(
                angle.abs() > 1e-6 && angle.abs() < 180.,
                "bend {} needs a nonzero angle below 180 degrees",
                i + 1
            );
            ensure!(
                radius > 1e-7 && (0. ..=1.).contains(&k),
                "bend {} needs a positive inside radius and K between 0 and 1",
                i + 1
            );
            bends.push(Bend { angle, radius, k });
        }
        let origin = if let Some(o) = f.get("origin") {
            let v = o.as_array().context("expected origin coordinates")?;
            ensure!(v.len() == 3, "expected three origin coordinates");
            DVec3::new(n(&v[0])?, n(&v[1])?, n(&v[2])?)
        } else {
            DVec3::ZERO
        };
        let mut punches = Vec::<Punch>::new();
        if let Some(list) = f.get("punches") {
            for (i, p) in list
                .as_array()
                .context("punches must be an array")?
                .iter()
                .enumerate()
            {
                for key in p.as_object().context("punch must be an object")?.keys() {
                    ensure!(
                        matches!(key.as_str(), "leg" | "along" | "across" | "diameter"),
                        "unknown punch field {key}"
                    );
                }
                let leg = n(&p["leg"])?;
                ensure!(
                    leg.fract() == 0. && leg >= 1. && leg <= legs.len() as f64,
                    "punch {} needs a leg number starting at 1",
                    i + 1
                );
                let leg = leg as usize - 1;
                let along = n(&p["along"])?;
                let across = n(&p["across"])?;
                let radius = n(&p["diameter"])? * 0.5;
                ensure!(
                    radius > 1e-7
                        && along - radius > 1e-7
                        && across - radius > 1e-7
                        && along + radius < legs[leg] - 1e-7
                        && across + radius < width - 1e-7,
                    "punch {} must lie inside one straight leg",
                    i + 1
                );
                for other in &punches {
                    ensure!(
                        other.leg != leg
                            || (along - other.along).hypot(across - other.across)
                                > radius + other.radius + 1e-7,
                        "punch {} overlaps another hole",
                        i + 1
                    );
                }
                punches.push(Punch {
                    leg,
                    along,
                    across,
                    radius,
                });
            }
        }
        Ok(Self {
            width,
            t,
            legs,
            bends,
            origin,
            punches,
        })
    }

    fn report(&self, part: &Value, id: &str) -> Value {
        let mut x = 0.;
        let mut rows = Vec::new();
        let mut punches = Vec::new();
        let mut removed_area = 0.;
        for (i, &length) in self.legs.iter().enumerate() {
            for p in self.punches.iter().filter(|p| p.leg == i) {
                punches.push(
                    json!({"leg":i+1,"x_mm":x+p.along,"y_mm":p.across,"diameter_mm":2.*p.radius}),
                );
                removed_area += std::f64::consts::PI * p.radius * p.radius;
            }
            x += length;
            if let Some(b) = self.bends.get(i) {
                let allow = b.angle.to_radians().abs() * (b.radius + b.k * self.t);
                rows.push(json!({"bend":i+1,"direction":if b.angle>0.{"UP"}else{"DOWN"},
                    "angle_deg":b.angle,"inner_radius_mm":b.radius,"k_factor":b.k,
                    "bend_allowance_mm":allow,"start_x_mm":x,"line_x_mm":x+0.5*allow,"end_x_mm":x+allow}));
                x += allow;
            }
        }
        json!({"part":part["id"],"feature":id,"length_mm":x,"width_mm":self.width,
            "thickness_mm":self.t,"blank_area_mm2":x*self.width-removed_area,"bends":rows,"punches":punches})
    }

    fn shape(&self) -> Result<Solid> {
        // Trace both material boundaries from tangent points on the geometric mid-thickness line.
        let mut low = Vec::new();
        let mut high = Vec::new();
        let mut cutters = Vec::new();
        let mut p = DVec2::new(0., self.t * 0.5);
        let mut heading: f64 = 0.;
        let mut tangent = DVec2::X;
        let mut normal = DVec2::Y;
        for (i, &leg) in self.legs.iter().enumerate() {
            let end = p + leg * tangent;
            let half = normal * self.t * 0.5;
            for hole in self.punches.iter().filter(|h| h.leg == i) {
                let entry = p + hole.along * tangent - half;
                let axis = DVec3::new(normal.x, 0., normal.y) * self.t;
                cutters.push(Solid::cylinder(hole.radius, axis).translate(DVec3::new(
                    entry.x,
                    hole.across,
                    entry.y,
                )));
            }
            low.push(Span {
                start: p - half,
                mid: None,
                end: end - half,
            });
            high.push(Span {
                start: p + half,
                mid: None,
                end: end + half,
            });
            p = end;
            if let Some(b) = self.bends.get(i) {
                let theta = b.angle.to_radians();
                let radius = b.radius + 0.5 * self.t;
                let center = p + normal * (theta.signum() * radius);
                let turn = |pt: DVec2, a: f64| center + DVec2::from_angle(a).rotate(pt - center);
                for (spans, offset) in [(&mut low, -half), (&mut high, half)] {
                    spans.push(Span {
                        start: p + offset,
                        mid: Some(turn(p + offset, theta * 0.5)),
                        end: turn(p + offset, theta),
                    });
                }
                p = turn(p, theta);
                heading += theta;
                tangent = DVec2::from_angle(heading);
                normal = tangent.perp();
            }
        }
        let pos = |uv: DVec2| DVec3::new(uv.x, 0., uv.y);
        let mut edges = Vec::new();
        for span in &low {
            edges.push(span.edge(false)?);
        }
        edges.push(Edge::line(
            pos(low.last().unwrap().end),
            pos(high.last().unwrap().end),
        )?);
        for span in high.iter().rev() {
            edges.push(span.edge(true)?);
        }
        edges.push(Edge::line(pos(high[0].start), pos(low[0].start))?);
        let plane = Surface {
            origin: DVec3::ZERO,
            axis_x: DVec3::X,
            axis_z: DVec3::NEG_Y,
            kind: SurfaceKind::Plane,
        };
        Face::face(&plane, &edges).context("folded strip section intersects or is invalid")?;
        let mut s = Solid::extrude(&edges, DVec3::Y * self.width)?;
        for tool in cutters {
            s = (&s - &tool).build()?;
        }
        Ok(s.translate(self.origin))
    }
}

struct Span {
    start: DVec2,
    mid: Option<DVec2>,
    end: DVec2,
}
impl Span {
    fn edge(&self, reverse: bool) -> Result<Edge> {
        let pos = |uv: DVec2| DVec3::new(uv.x, 0., uv.y);
        let (a, b) = if reverse {
            (self.end, self.start)
        } else {
            (self.start, self.end)
        };
        Ok(match self.mid {
            Some(m) => Edge::arc_3pts(pos(a), pos(m), pos(b))?,
            None => Edge::line(pos(a), pos(b))?,
        })
    }
}

pub(crate) fn folded(f: &Value, params: &Value) -> Result<Solid> {
    if f["op"] == "flanged_tray" {
        tray::Tray::parse(f, params)?.shape()
    } else {
        Strip::parse(f, params)?.shape()
    }
}

pub fn is_developable_feature(feature: &Value) -> bool {
    matches!(feature["op"].as_str(), Some("bent_strip" | "flanged_tray"))
}

fn standalone<'a>(part: &'a Value, id: &str) -> Result<&'a Value> {
    let features = part["features"]
        .as_array()
        .context("missing part feature list")?;
    ensure!(
        features.len() == 1 && part.get("source").is_none(),
        "flat pattern requires a standalone sheet-metal feature; additional geometry has no developed mapping"
    );
    let f = &features[0];
    ensure!(
        f["id"] == id && is_developable_feature(f),
        "expected a bent_strip or flanged_tray feature named {id}"
    );
    Ok(f)
}

pub(crate) fn nominal_flat_report(part: &Value, feature_id: &str) -> Result<Value> {
    flat_report(part, feature_id, false)
}

pub fn flat_pattern(part: &Value, feature_id: &str) -> Result<Value> {
    flat_report(part, feature_id, true)
}

fn flat_report(part: &Value, feature_id: &str, verify_shape: bool) -> Result<Value> {
    let spec = standalone(part, feature_id)?;
    if spec["op"] == "flanged_tray" {
        let tray = tray::Tray::parse(spec, &part["parameters"])?;
        if verify_shape {
            tray.shape()?;
        }
        return Ok(tray.report(part, feature_id));
    }
    let strip = Strip::parse(spec, &part["parameters"])?;
    if verify_shape {
        strip.shape()?;
    }
    Ok(strip.report(part, feature_id))
}

fn flat_document() -> Drawing {
    let mut doc = Drawing::new();
    doc.header.version = AcadVersion::R2007;
    doc.header.default_drawing_units = Units::Millimeters;
    doc.header.drawing_units = DrawingUnits::Metric;
    for (name, color) in [("CUT", 7), ("BEND_UP", 3), ("BEND_DOWN", 5), ("NOTES", 8)] {
        doc.add_layer(Layer {
            name: name.into(),
            color: Color::from_index(color),
            ..Default::default()
        });
    }
    doc
}

pub fn write_flat_dxf(part: &Value, feature_id: &str, mut writer: impl Write) -> Result<Value> {
    let report = flat_pattern(part, feature_id)?;
    let mut doc = flat_document();
    if report["kind"] == "flanged_tray" {
        tray::write_entities(&report, &mut doc)?;
        doc.save(&mut writer)?;
        return Ok(report);
    }
    let length = report["length_mm"].as_f64().unwrap();
    let width = report["width_mm"].as_f64().unwrap();
    let mut add = |shape: EntityType, layer: &str| {
        let mut e = Entity::new(shape);
        e.common.layer = layer.into();
        doc.add_entity(e);
    };
    let mut outline = LwPolyline::default();
    outline.set_is_closed(true);
    outline.vertices = [(0., 0.), (length, 0.), (length, width), (0., width)]
        .into_iter()
        .map(|(x, y)| LwPolylineVertex {
            x,
            y,
            ..Default::default()
        })
        .collect();
    add(EntityType::LwPolyline(outline), "CUT");
    let point = |x, y| Point::new(x, y, 0.);
    for p in report["punches"].as_array().unwrap() {
        add(
            EntityType::Circle(Circle {
                center: point(p["x_mm"].as_f64().unwrap(), p["y_mm"].as_f64().unwrap()),
                radius: p["diameter_mm"].as_f64().unwrap() * 0.5,
                ..Default::default()
            }),
            "CUT",
        );
    }
    let note = |x, y, text: String| {
        EntityType::Text(Text {
            location: point(x, y),
            text_height: 2.5,
            value: text,
            ..Default::default()
        })
    };
    add(
        note(
            0.,
            -5.,
            format!(
                "{} / {}   FLAT {:.3} x {:.3}   THK {:.3} mm",
                part["id"].as_str().unwrap_or(""),
                feature_id,
                length,
                width,
                report["thickness_mm"].as_f64().unwrap()
            ),
        ),
        "NOTES",
    );
    for (i, b) in report["bends"].as_array().unwrap().iter().enumerate() {
        let x = b["line_x_mm"].as_f64().unwrap();
        let angle = b["angle_deg"].as_f64().unwrap();
        let direction = b["direction"].as_str().unwrap();
        add(
            EntityType::Line(Line::new(point(x, 0.), point(x, width))),
            if angle > 0. { "BEND_UP" } else { "BEND_DOWN" },
        );
        add(
            note(
                0.,
                -10. - 5. * i as f64,
                format!(
                    "B{}   X {:.3}   {} {:.3} DEG   INSIDE R {:.3}   K {:.4}",
                    i + 1,
                    x,
                    direction,
                    angle.abs(),
                    b["inner_radius_mm"].as_f64().unwrap(),
                    b["k_factor"].as_f64().unwrap()
                ),
            ),
            "NOTES",
        );
    }
    doc.save(&mut writer)?;
    Ok(report)
}
