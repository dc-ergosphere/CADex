//! Develop the trimmed boundary of one planar face into its local XY drawing.
use crate::kernel::Shape;
use anyhow::{Context, Result, bail, ensure};
use cadrum::{DVec2, DVec3, SurfaceKind, Tessellation};
use dxf::{
    Drawing, LwPolylineVertex, Point,
    entities::{Circle, Entity, EntityType, LwPolyline},
    enums::{AcadVersion, DrawingUnits, Units},
    tables::Layer,
};
use serde_json::{Value, json};
use std::{collections::HashMap, io::Write};

#[derive(Clone, Copy)]
pub(crate) struct Segment {
    pub from: DVec2,
    pub to: DVec2,
    pub bulge: f64,
}
impl Segment {
    fn reversed(self) -> Self {
        Self {
            from: self.to,
            to: self.from,
            bulge: -self.bulge,
        }
    }
    pub(crate) fn signed_area(self, reference: DVec2) -> f64 {
        let cross = (self.from - reference).perp_dot(self.to - reference) * 0.5;
        if self.bulge.abs() < 1e-10 {
            return cross;
        }
        let angle = 4. * self.bulge.atan();
        let radius = self.from.distance(self.to) / (2. * (angle / 2.).sin().abs());
        cross + radius * radius * (angle - angle.sin()) / 2.
    }
}

pub fn write(
    shape: &Shape,
    point: [f64; 3],
    normal: Option<[f64; 3]>,
    x_axis: Option<[f64; 3]>,
    deflection: f64,
    writer: impl Write,
) -> Result<Value> {
    let point = DVec3::from_array(point);
    ensure!(
        point.is_finite() && deflection.is_finite() && deflection > 0.,
        "Expected finite point and positive chord tolerance"
    );
    let direction = normal
        .map(|a| {
            DVec3::from_array(a)
                .try_normalize()
                .context("Invalid selection normal")
        })
        .transpose()?;
    let mut found = None;
    for solid in &shape.0 {
        for face in solid.iter_face() {
            let Some(s) = face.surface() else { continue };
            if !matches!(s.kind, SurfaceKind::Plane) {
                continue;
            }
            let (hit, n) = face.project(point);
            if point.distance(hit) > 1e-6 || direction.is_some_and(|d| d.dot(n) < 1. - 1e-7) {
                continue;
            }
            ensure!(
                found.is_none(),
                "Ambiguous planar face. Pick its interior or supply its outward normal."
            );
            found = Some((solid, face, s, n));
        }
    }
    let (solid, face, s, n) = found.context("No planar face at selection point and normal")?;
    let n = n.try_normalize().context("Cannot determine face normal")?;
    let hint = x_axis
        .map(DVec3::from_array)
        .unwrap_or(if n.x.abs() < 0.95 { DVec3::X } else { DVec3::Y });
    let hint = hint.try_normalize().context("Invalid profile X axis")?;
    let y = n.cross(hint);
    ensure!(
        y.length() > 1e-12,
        "X axis must have a component in the plane"
    );
    let y = y.normalize();
    let x = y.cross(n);
    // Project the world origin onto the plane. This frame is independent of the pick.
    let origin = n * n.dot(s.origin);
    let flatten = |p: DVec3| DVec2::new((p - origin).dot(x), (p - origin).dot(y));
    let mut circular_edges = HashMap::new();
    for side in solid.iter_face() {
        let Some(s) = side.surface() else { continue };
        // A plane cuts a sphere in a circle. For the other revolution
        // surfaces, the plane must also be perpendicular to their axis.
        let perpendicular = n.cross(s.axis_z).length() <= 1e-12;
        let radius = match s.kind {
            SurfaceKind::Cylinder { radius } if perpendicular => Some(radius),
            SurfaceKind::Cone { .. } | SurfaceKind::Torus { .. } if perpendicular => None,
            SurfaceKind::Sphere { .. } => None,
            _ => continue,
        };
        let center = flatten(s.origin);
        for e in side.iter_edge() {
            let radius = radius.unwrap_or_else(|| flatten(e.start_point()).distance(center));
            if radius > 1e-7 {
                circular_edges.insert(e.id(), (center, radius));
            }
        }
    }
    let t = Tessellation {
        deflection_linear: deflection,
        deflection_angular: 0.06,
        relative_linear: false,
    };
    let mut circles = Vec::new();
    let mut edges = Vec::new();
    let mut chord_edges = 0;
    for edge in face.iter_edge() {
        let points: Vec<_> = edge
            .approximation_segments(t)
            .into_iter()
            .map(flatten)
            .collect();
        ensure!(points.len() >= 2, "Failed to discretize profile boundary");
        let a = points[0];
        let b = *points.last().unwrap();
        if let Some(&(center, radius)) = circular_edges.get(&edge.id())
            && points
                .iter()
                .all(|p| (p.distance(center) - radius).abs() < 1e-6)
        {
            if a.distance(b) < 1e-7 {
                circles.push((center, radius));
                continue;
            }
            let angle: f64 = points
                .windows(2)
                .map(|pair| {
                    let d = pair[0] - center;
                    let e = pair[1] - center;
                    d.perp_dot(e).atan2(d.dot(e))
                })
                .sum();
            edges.push(vec![Segment {
                from: a,
                to: b,
                bulge: (angle / 4.).tan(),
            }]);
        } else {
            chord_edges += usize::from(points.len() > 2);
            edges.push(
                points
                    .windows(2)
                    .filter(|p| p[0].distance(p[1]) > 1e-10)
                    .map(|p| Segment {
                        from: p[0],
                        to: p[1],
                        bulge: 0.,
                    })
                    .collect(),
            );
        }
    }
    let mut loops = Vec::new();
    while let Some(mut wire) = edges.pop() {
        ensure!(!wire.is_empty(), "Degenerate planar boundary");
        while wire[0].from.distance(wire.last().unwrap().to) > 1e-6 {
            let end = wire.last().unwrap().to;
            let next = edges
                .iter()
                .enumerate()
                .filter_map(|(i, e)| {
                    if e.first()?.from.distance(end) <= 1e-6 {
                        Some((i, false))
                    } else if e.last()?.to.distance(end) <= 1e-6 {
                        Some((i, true))
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>();
            let [(i, reverse)] = next.as_slice() else {
                bail!("Open or branching planar boundary")
            };
            let mut e = edges.swap_remove(*i);
            if *reverse {
                e = e.into_iter().rev().map(Segment::reversed).collect();
            }
            wire.extend(e);
        }
        loops.push(wire);
    }
    let mut areas = circles
        .iter()
        .map(|(_, r)| std::f64::consts::PI * r * r)
        .collect::<Vec<_>>();
    areas.extend(loops.iter().map(|w| {
        w.iter()
            .copied()
            .map(|s| s.signed_area(w[0].from))
            .sum::<f64>()
            .abs()
    }));
    let drawn_area = 2. * areas.iter().copied().fold(0_f64, f64::max) - areas.iter().sum::<f64>();
    let boundary_length = loops
        .iter()
        .flatten()
        .map(|s| s.from.distance(s.to))
        .sum::<f64>()
        + circles
            .iter()
            .map(|(_, r)| std::f64::consts::TAU * r)
            .sum::<f64>();
    ensure!(
        (drawn_area - face.area()).abs() <= 1e-6 + 2. * deflection * boundary_length,
        "DXF boundary area disagrees with the selected face"
    );
    cut_dxf(
        circles.iter().copied(),
        loops.iter().map(Vec::as_slice),
        writer,
    )?;
    Ok(
        json!({"origin_mm":origin.to_array(),"x_axis":x.to_array(),"y_axis":y.to_array(),"normal":n.to_array(),"units":"mm","scale":1,
        "loops":areas.len(),"circles":circles.len(),"faceted_edges":chord_edges,"chord_tolerance_mm":deflection,"face_area_mm2":face.area(),"dxf_area_mm2":drawn_area}),
    )
}

pub(crate) fn cut_dxf<'a>(
    circles: impl IntoIterator<Item = (DVec2, f64)>,
    loops: impl IntoIterator<Item = &'a [Segment]>,
    mut writer: impl Write,
) -> Result<()> {
    let mut d = Drawing::new();
    d.header.version = AcadVersion::R2007;
    d.header.default_drawing_units = Units::Millimeters;
    d.header.drawing_units = DrawingUnits::Metric;
    d.add_layer(Layer {
        name: "CUT".into(),
        ..Default::default()
    });
    let mut add = |e| {
        let mut entity = Entity::new(e);
        entity.common.layer = "CUT".into();
        d.add_entity(entity);
    };
    for (center, radius) in circles {
        add(EntityType::Circle(Circle {
            center: Point::new(center.x, center.y, 0.),
            radius,
            ..Default::default()
        }));
    }
    for wire in loops {
        let mut poly = LwPolyline {
            vertices: wire
                .iter()
                .map(|s| LwPolylineVertex {
                    x: s.from.x,
                    y: s.from.y,
                    bulge: s.bulge,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        poly.set_is_closed(true);
        add(EntityType::LwPolyline(poly));
    }
    d.save(&mut writer)?;
    Ok(())
}
