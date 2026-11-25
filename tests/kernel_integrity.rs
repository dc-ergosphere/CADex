use cadex::{integrity, parts};
use cadrum::{DVec3, Edge, ProfileOrient, Solid};
use serde_json::json;
use std::process::Command;

fn distance(a: &Solid, b: &Solid, expected: f64) -> (DVec3, DVec3) {
    let (gap, p, q) = integrity::clearance(a, b).unwrap();
    let (p, q) = (DVec3::from_array(p), DVec3::from_array(q));
    assert!((gap - expected).abs() < 1e-7, "{gap} vs {expected}");
    assert!(
        (gap - p.distance(q)).abs() < 1e-7,
        "witness points {p:?}, {q:?} disagree with gap {gap}"
    );
    (p, q)
}

#[test]
fn coaxial_clearance_and_witness_points() {
    let sleeve = (Solid::cylinder(8., DVec3::Z * 20.) - Solid::cylinder(3.1, DVec3::Z * 20.))
        .build()
        .unwrap();
    let pin = Solid::cylinder(3., DVec3::Z * 16.).translate(DVec3::Z * 2.);
    let (p, q) = distance(&sleeve, &pin, 0.1);
    assert!((p.x.hypot(p.y) - 3.1).abs() < 1e-7 && (q.x.hypot(q.y) - 3.).abs() < 1e-7);
}

#[test]
fn touching_and_fully_contained_solids_have_zero_gap() {
    let block = Solid::cube(DVec3::ZERO, DVec3::splat(8.));
    distance(&block, &block.clone().translate(DVec3::Z * 8.), 0.);
    distance(&block, &Solid::sphere(1.).translate(DVec3::splat(3.)), 0.);
}

#[test]
fn rigid_rotation_preserves_oblique_gap() {
    let a = Solid::cube(DVec3::ZERO, DVec3::new(9., 11., 0.7));
    let b = a.clone().translate(DVec3::Z * 1.2);
    let rotation = |s: Solid| {
        s.rotate(
            DVec3::new(3., 4., 5.),
            DVec3::new(1., 1., 1.).normalize(),
            71_f64.to_radians(),
        )
    };
    let (p, q) = distance(&rotation(a), &rotation(b), 0.5);
    assert!((q - p).abs().min_element() > 0.01);
}

#[test]
fn self_intersecting_pipe_is_rejected_for_new_and_imported_geometry() {
    let profile = Edge::circle(3., DVec3::X).unwrap();
    let spine = vec![
        Edge::line(DVec3::ZERO, DVec3::new(15., 0., 0.)).unwrap(),
        Edge::arc_3pts(
            DVec3::new(15., 0., 0.),
            DVec3::new(16., 1., 0.),
            DVec3::new(15., 2., 0.),
        )
        .unwrap(),
        Edge::line(DVec3::new(15., 2., 0.), DVec3::new(0., 2., 0.)).unwrap(),
    ];
    let bad = Solid::sweep([&profile], &spine, ProfileOrient::Torsion).unwrap();
    assert!(bad.volume() > 0.);
    assert!(integrity::validate(&bad).is_err());
    let imported = parts::build_part_from_base(&json!({"id":"imported","features":[]}), Some(bad));
    assert!(format!("{:#}", imported.unwrap_err()).contains("imported base"));
    let made = parts::build_part(&json!({"id":"pipe","features":[{"id":"fold","op":"sweep",
        "plane":"YZ","profile":{"diameter":6},"path":{"start":[0,0,0],"segments":[
            {"to":[15,0,0]},{"via":[16,1,0],"to":[15,2,0]},{"to":[0,2,0]}]}}]}));
    assert!(format!("{:#}", made.unwrap_err()).contains("pipe.fold"));
}

#[test]
fn extreme_inputs_return_json_errors_before_native_box_construction() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("oversized.json");
    for (size, origin) in [
        (json!([1, 1, 1]), json!([1e20, 1e20, 1e20])),
        (json!([1e100, 1e100, 1e100]), json!([0, 0, 0])),
    ] {
        let project = json!({"format":"cadex/1","units":"mm","parts":[{"id":"qa","features":[{"op":"box","id":"out_of_range","size":size,"origin":origin}]}]});
        std::fs::write(&path, serde_json::to_vec(&project).unwrap()).unwrap();
        let run = Command::new(env!("CARGO_BIN_EXE_cadex"))
            .arg("validate")
            .arg(&path)
            .output()
            .unwrap();
        assert_eq!(run.status.code(), Some(1));
        let response: serde_json::Value = serde_json::from_slice(&run.stdout).unwrap();
        assert_eq!(response["ok"], false);
        assert!(
            response["error"]
                .as_str()
                .unwrap()
                .contains("floating-point resolution")
        );
    }
}

#[test]
fn cone_tip_below_resolution_returns_a_structured_error() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cone.json");
    let profile = json!({"id":"tip","op":"cone","length":2,"base_diameter":5,"end_diameter":5e-8});
    let project =
        json!({"format":"cadex/1","units":"mm","parts":[{"id":"shaft","features":[profile]}]});
    std::fs::write(&path, serde_json::to_vec(&project).unwrap()).unwrap();
    let run = Command::new(env!("CARGO_BIN_EXE_cadex"))
        .arg("validate")
        .arg(&path)
        .output()
        .unwrap();
    assert_eq!(run.status.code(), Some(1));
    let response: serde_json::Value = serde_json::from_slice(&run.stdout).unwrap();
    assert_eq!(response["ok"], false);
    assert!(response["error"].as_str().unwrap().contains("cone radii"));

    for (a, b) in [(0., 3.), (3., 0.), (3., 1.)] {
        let part = json!({"id":"shaft","features":[{"id":"taper","op":"cone","length":12,"axis":[1,2,3],"base_diameter":a*2.,"end_diameter":b*2.}]});
        let solid = parts::build_part(&part).unwrap();
        assert!(
            (solid.volume() - 4. * std::f64::consts::PI * (a * a + a * b + b * b)).abs() < 1e-8
        );
        assert!(
            solid
                .iter_face()
                .filter_map(|f| f.surface())
                .any(|s| matches!(s.kind, cadrum::SurfaceKind::Cone { .. }))
        );
    }
}
