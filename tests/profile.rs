use cadex::{
    kernel::Shape,
    parts::build_part,
    profile,
    project::{Model, Project},
};
use cadrum::{DVec3, Solid};
use dxf::{Drawing, entities::EntityType, enums::Units};
use serde_json::{Value, json};
use std::f64::consts::PI;

fn close(actual: f64, wanted: f64) {
    assert!((actual - wanted).abs() < 1e-7, "{actual} != {wanted}");
}
fn export(
    shape: &Shape,
    p: [f64; 3],
    n: Option<[f64; 3]>,
    x: Option<[f64; 3]>,
) -> (Value, Drawing) {
    let mut out = Vec::new();
    let report = profile::write(shape, p, n, x, 0.01, &mut out).unwrap();
    let file = Drawing::load(&mut out.as_slice()).unwrap();
    assert_eq!(file.header.default_drawing_units, Units::Millimeters);
    assert!(file.entities().all(|e| e.common.layer == "CUT"));
    (report, file)
}

#[test]
fn machined_plate_writes_exact_circles_and_independently_measured_rectangle() {
    let p: Project = serde_json::from_str(include_str!("../examples/plate.json")).unwrap();
    let m = Model::build(&p).unwrap();
    let (r, d) = export(
        m.shape("plate").unwrap(),
        [50., 30., 8.],
        Some([0., 0., 1.]),
        None,
    );
    assert_eq!(
        (
            r["circles"].as_u64(),
            r["loops"].as_u64(),
            r["faceted_edges"].as_u64()
        ),
        (Some(4), Some(5), Some(0))
    );
    let mut holes = vec![];
    let mut outline = vec![];
    for e in d.entities() {
        match &e.specific {
            EntityType::Circle(c) => {
                close(c.radius, 3.3);
                holes.push((c.center.x.round() as i32, c.center.y.round() as i32));
            }
            EntityType::LwPolyline(p) => {
                assert!(p.is_closed());
                assert_eq!(p.vertices.len(), 4);
                for v in &p.vertices {
                    close(v.bulge, 0.);
                    outline.push((v.x.round() as i32, v.y.round() as i32));
                }
            }
            other => panic!("Unexpected CUT entity: {other:?}"),
        }
    }
    holes.sort();
    outline.sort();
    assert_eq!(holes, [(10, 10), (10, 50), (90, 10), (90, 50)]);
    assert_eq!(outline, [(0, 0), (0, 60), (100, 0), (100, 60)]);
    let expected = 6000. - 4. * PI * 3.3_f64.powi(2);
    close(r["dxf_area_mm2"].as_f64().unwrap(), expected);
    close(r["face_area_mm2"].as_f64().unwrap(), expected);
}

#[test]
fn oriented_vertical_face_uses_authored_x_axis_and_outward_normal() {
    let shape = Shape(vec![Solid::cube(
        DVec3::new(3., 4., 5.),
        DVec3::new(15., 14., 13.),
    )]);
    let (r, d) = export(
        &shape,
        [15., 9., 9.],
        Some([1., 0., 0.]),
        Some([0., 0., 1.]),
    );
    assert_eq!(r["origin_mm"], json!([15., 0., 0.]));
    assert_eq!(r["x_axis"], json!([0., 0., 1.]));
    assert_eq!(r["y_axis"], json!([0., -1., 0.]));
    close(r["dxf_area_mm2"].as_f64().unwrap(), 80.);
    let EntityType::LwPolyline(p) = &d.entities().next().unwrap().specific else {
        panic!("missing outline")
    };
    let mut pts = p
        .vertices
        .iter()
        .map(|v| (v.x.round() as i32, v.y.round() as i32))
        .collect::<Vec<_>>();
    pts.sort();
    assert_eq!(pts, [(5, -14), (5, -4), (13, -14), (13, -4)]);
    let diagonal = DVec3::new(1., 2., 3.).normalize();
    let angle = 31_f64.to_radians();
    let q = cadrum::DQuat::from_axis_angle(diagonal, angle);
    let part = Shape(vec![shape.0[0].clone().rotate(
        DVec3::ZERO,
        diagonal,
        angle,
    )]);
    let (r, _) = export(
        &part,
        (q * DVec3::new(15., 9., 9.)).to_array(),
        Some((q * DVec3::X).to_array()),
        Some((q * DVec3::Z).to_array()),
    );
    close(r["dxf_area_mm2"].as_f64().unwrap(), 80.);
}

#[test]
fn obround_exports_two_semicircular_bulges_and_two_tangents() {
    let solid=build_part(&json!({"id":"obround","features":[{"id":"outline","op":"extrude","length":3,
       "profile":{"start":[0,-5],"segments":[{"to":[20,-5]},{"via":[25,0],"to":[20,5]},{"to":[0,5]},{"via":[-5,0],"to":[0,-5]}]}}]})).unwrap();
    let (r, d) = export(&Shape(vec![solid]), [10., 0., 3.], None, None);
    assert_eq!(r["faceted_edges"], 0);
    assert_eq!(r["loops"], 1);
    let EntityType::LwPolyline(p) = &d.entities().next().unwrap().specific else {
        panic!("missing obround")
    };
    assert!(p.is_closed());
    assert_eq!(p.vertices.len(), 4);
    let mut bulges = p
        .vertices
        .iter()
        .map(|v| v.bulge)
        .filter(|b| b.abs() > 1e-10);
    let a = bulges.next().unwrap();
    let b = bulges.next().unwrap();
    close(a.abs(), 1.);
    close(a, b);
    assert!(bulges.next().is_none());
    close(r["dxf_area_mm2"].as_f64().unwrap(), 200. + 25. * PI);
}

#[test]
fn trim_and_ambiguous_boundary_selection_leave_no_partial_drawing() {
    let b = Shape(vec![Solid::cube(DVec3::ZERO, DVec3::splat(10.))]);
    for (point, normal, x, word) in [
        ([0., 0., 5.], None, None, "Ambiguous"),
        ([3., 3., 3.], None, None, "No planar face"),
        ([3., 3., 10.], Some([0., 0., -1.]), None, "No planar face"),
        ([3., 3., 10.], None, Some([0., 0., 1.]), "X axis"),
    ] {
        let mut out = Vec::new();
        let e = profile::write(&b, point, normal, x, 0.01, &mut out).unwrap_err();
        assert!(format!("{e:#}").contains(word), "{e:#}");
        assert!(out.is_empty());
    }
    let (_, d) = export(&b, [0., 0., 5.], Some([0., -1., 0.]), None);
    assert_eq!(d.entities().count(), 1);
    let with_hole = build_part(
        &json!({"id":"block","features":[{"id":"stock","op":"box","size":[10,10,2]},
       {"id":"hole","op":"holes","diameter":4,"centers":[[5,5,0]]}]}),
    )
    .unwrap();
    assert!(
        profile::write(
            &Shape(vec![with_hole]),
            [5., 5., 2.],
            None,
            None,
            0.01,
            vec![]
        )
        .is_err()
    );
}

#[test]
fn circular_mouth_on_countersink_is_a_drillable_exact_circle() {
    let part = build_part(
        &json!({"id":"block","features":[{"id":"blank","op":"box","size":[24,12,5]},
         {"id":"screw","op":"holes","diameter":4,"centers":[[7,6,5]],"axis":[0,0,-1],
          "countersink":{"diameter":8,"angle":90}}]}),
    )
    .unwrap();
    let (r, d) = export(&Shape(vec![part]), [18., 5., 5.], None, None);
    assert_eq!(r["circles"], 1);
    assert_eq!(r["faceted_edges"], 0);
    let c = d
        .entities()
        .find_map(|e| match &e.specific {
            EntityType::Circle(c) => Some(c),
            _ => None,
        })
        .unwrap();
    close(c.center.x, 7.);
    close(c.center.y, 6.);
    close(c.radius, 4.);
    close(r["dxf_area_mm2"].as_f64().unwrap(), 288. - PI * 16.);
}

#[test]
fn coordinates_far_from_origin_preserve_submillimetre_cross_terms() {
    let a = DVec3::new(100_000_000.125, 100_000_000.25, 0.);
    let solid = Solid::cube(a, a + DVec3::new(7.25, 3.75, 2.));
    let mut buf = Vec::new();
    let r = profile::write(
        &Shape(vec![solid]),
        (a + DVec3::new(3., 2., 2.)).to_array(),
        None,
        None,
        1e-4,
        &mut buf,
    )
    .unwrap();
    close(r["dxf_area_mm2"].as_f64().unwrap(), 7.25 * 3.75);
}

#[test]
fn oblique_bore_exports_chorded_ellipse_within_area_error_bound() {
    let shape = Shape(vec![
        build_part(
            &json!({"id":"plate","features":[{"id":"stock","op":"box","size":[30,30,2]},
         {"id":"hole","op":"holes","diameter":8,"centers":[[15,15,2]],"axis":[1,0,1]}]}),
        )
        .unwrap(),
    ]);
    let p = [5., 5., 2.];
    let (r, d) = export(&shape, p, None, None);
    let expected = 900. - 16. * PI * 2_f64.sqrt();
    assert_eq!(r["circles"], 0);
    assert_eq!(r["faceted_edges"], 1);
    close(r["face_area_mm2"].as_f64().unwrap(), expected);
    assert!((r["dxf_area_mm2"].as_f64().unwrap() - expected).abs() < 0.1);
    assert!(d.entities().all(|e|matches!(&e.specific,EntityType::LwPolyline(p) if p.is_closed() && p.vertices.iter().all(|v|v.bulge == 0.))));
}
