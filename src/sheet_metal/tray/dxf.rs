use anyhow::Result;
use cadrum::DVec2;
use dxf::entities::{Circle, Entity, EntityType, Line, LwPolyline, Text};
use dxf::{Drawing, LwPolylineVertex, Point};
use serde_json::Value;

fn xy(v: &Value) -> Result<DVec2> {
    Ok(DVec2::from_array(serde_json::from_value(v.clone())?))
}
fn point(p: DVec2) -> Point {
    Point::new(p.x, p.y, 0.)
}
fn add(doc: &mut Drawing, layer: &str, kind: EntityType) {
    let mut e = Entity::new(kind);
    e.common.layer = layer.into();
    doc.add_entity(e);
}
fn loop_entity(points: impl IntoIterator<Item = (DVec2, f64)>) -> EntityType {
    let mut poly = LwPolyline::default();
    poly.set_is_closed(true);
    poly.vertices = points
        .into_iter()
        .map(|(p, bulge)| LwPolylineVertex {
            x: p.x,
            y: p.y,
            bulge,
            ..Default::default()
        })
        .collect();
    EntityType::LwPolyline(poly)
}
fn note(doc: &mut Drawing, at: DVec2, text: String) {
    add(
        doc,
        "NOTES",
        EntityType::Text(Text {
            location: point(at),
            text_height: 2.5,
            value: text,
            ..Default::default()
        }),
    );
}
pub(in crate::sheet_metal) fn write_entities(report: &Value, doc: &mut Drawing) -> Result<()> {
    let vertices = report["cut_outline_mm"]
        .as_array()
        .unwrap()
        .iter()
        .map(xy)
        .collect::<Result<Vec<_>>>()?;
    add(
        doc,
        "CUT",
        loop_entity(vertices.into_iter().map(|p| (p, 0.))),
    );
    for punch in report["punches"].as_array().unwrap() {
        if let Some(d) = punch["diameter_mm"].as_f64() {
            add(
                doc,
                "CUT",
                EntityType::Circle(Circle {
                    center: Point::new(
                        punch["x_mm"].as_f64().unwrap(),
                        punch["y_mm"].as_f64().unwrap(),
                        0.,
                    ),
                    radius: 0.5 * d,
                    ..Default::default()
                }),
            );
        } else {
            let a = xy(&punch["flat_slot_centres_mm"][0])?;
            let b = xy(&punch["flat_slot_centres_mm"][1])?;
            let n = (b - a).normalize().perp() * (0.5 * punch["slot_mm"][1].as_f64().unwrap());
            add(
                doc,
                "CUT",
                loop_entity([(a - n, 0.), (b - n, 1.), (b + n, 0.), (a + n, 1.)]),
            );
        }
    }
    let lo = xy(&report["flat_bounds_mm"][0])?;
    note(
        doc,
        lo - DVec2::Y * 5.,
        format!(
            "{} / {}  BLANK {:.3} x {:.3} mm  THK {:.3}  MARKED FACE +Z",
            report["part"].as_str().unwrap(),
            report["feature"].as_str().unwrap(),
            report["length_mm"].as_f64().unwrap(),
            report["width_mm"].as_f64().unwrap(),
            report["thickness_mm"].as_f64().unwrap()
        ),
    );
    for row in report["bends"].as_array().unwrap() {
        let a = xy(&row["line_mm"][0])?;
        let b = xy(&row["line_mm"][1])?;
        let up = row["direction"] == "UP";
        let i = row["bend"].as_u64().unwrap();
        add(
            doc,
            if up { "BEND_UP" } else { "BEND_DOWN" },
            EntityType::Line(Line::new(point(a), point(b))),
        );
        note(
            doc,
            a + (b - a).normalize() * 2. + DVec2::splat(0.4),
            format!("B{i}"),
        );
        note(
            doc,
            lo - DVec2::Y * (5. + 4. * i as f64),
            format!(
                "B{i} {}  {} {:.3} DEG  INSIDE R {:.3}  K {:.4}  BA {:.3}  LEG {:.3}  SPAN {:.3} mm",
                row["edge"].as_str().unwrap(),
                row["direction"].as_str().unwrap(),
                row["angle_deg"].as_f64().unwrap().abs(),
                row["inner_radius_mm"].as_f64().unwrap(),
                row["k_factor"].as_f64().unwrap(),
                row["bend_allowance_mm"].as_f64().unwrap(),
                row["leg_mm"].as_f64().unwrap(),
                row["bend_length_mm"].as_f64().unwrap()
            ),
        );
    }
    Ok(())
}
