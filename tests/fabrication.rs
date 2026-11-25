use cadex::{
    assembly_sheet, drawings, fabrication, mass, parts,
    project::{Model, Project, apply, resolve_drawing},
};
use cadrum::DVec3;
use serde_json::json;
use std::{collections::BTreeMap, f64::consts::PI};

fn project() -> Project {
    serde_json::from_str(include_str!("../examples/welded_frame.json")).unwrap()
}

fn approx(actual: f64, expected: f64, tol: f64) {
    assert!(
        (actual - expected).abs() < tol,
        "expected {expected}, got {actual}"
    );
}

// Difference of the independently calculated areas of two radius-corner rectangles.
fn area(width: f64, height: f64) -> f64 {
    let rounded = |w: f64, h: f64, r: f64| w * h - (4. - PI) * r * r;
    rounded(width, height, 6.) - rounded(width - 6., height - 6., 3.)
}

fn qualify(p: &Project, length: f64, width: f64) {
    let m = Model::build(p).unwrap();
    m.checks(p).unwrap();
    let frame = m.shape("machine_frame").unwrap();
    for (actual, nominal) in frame.bounds().iter().zip([0., 0., 0., length, width, 250.]) {
        approx(*actual, nominal, 1e-5)
    }
    let cuts = fabrication::cut_list(p, &m, "machine_frame").unwrap();
    let rows = cuts.as_array().unwrap();
    assert_eq!(rows.len(), 3);
    let mut required = 0.;
    for row in rows {
        let cut = match row["ref"].as_str().unwrap() {
            "side_rail" => length,
            "cross_rail" => width - 100.,
            "corner_post" => 170.,
            other => panic!("{other}"),
        };
        assert_eq!(row["quantity"], 4);
        assert_eq!(row["stock_length_mm"], cut);
        assert_eq!(row["start_miter_deg"], 0.);
        assert_eq!(row["end_miter_deg"], 0.);
        required += row["total_stock_mm"].as_f64().unwrap();
    }
    approx(required, 4. * (length + width - 100. + 170.), 1e-7);
    let vent_volume = 2. * PI * 3.25_f64.powi(2) * 3.;
    let steel_volume = 4.
        * (area(50., 40.) * length + area(25., 40.) * (width - 100.) + area(25., 25.) * 170.
            - vent_volume);
    approx(
        mass::properties(p, &m, "machine_frame").unwrap()["mass_kg"]
            .as_f64()
            .unwrap(),
        steel_volume * 7850. / 1e9,
        1e-7,
    );
    // Check paired trimmed faces at actual wall material for all sixteen
    // butt contacts, independently of collision detection and overall bounds.
    let occurrences: BTreeMap<_, _> = m
        .leaves("machine_frame")
        .unwrap()
        .iter()
        .map(|occ| {
            (
                occ.path.as_str(),
                m.shape(&occ.reference)
                    .unwrap()
                    .transformed(occ.transform)
                    .unwrap(),
            )
        })
        .collect();
    let face_at = |part: &str, point: DVec3| {
        let error = occurrences[part].0[0]
            .iter_face()
            .map(|f| f.project(point).0.distance(point))
            .fold(f64::INFINITY, f64::min);
        approx(error, 0., 1e-6);
    };
    for (tier, z) in [("lower", 0.), ("upper", 210.)] {
        for (side, x, post_suffix) in [("left", 31.5, "L"), ("right", length - 53.5, "R")] {
            for (rail, y, post_prefix, post_y) in [
                ("front", 50., "F", 25.),
                ("back", width - 50., "B", width - 25.),
            ] {
                let rail_path = format!("{tier}/{rail}");
                let cross_path = format!("{tier}/{side}");
                let post_path = format!("post_{post_prefix}{post_suffix}");
                let cross_point = DVec3::new(x, y, z + 20.);
                face_at(&cross_path, cross_point);
                face_at(&rail_path, cross_point);
                let post_point = DVec3::new(x, post_y, if tier == "lower" { 40. } else { 210. });
                face_at(&post_path, post_point);
                face_at(&rail_path, post_point);
            }
        }
    }
    let tmp = tempfile::tempdir().unwrap();
    fabrication::write_cut_list(&cuts, &tmp.path().join("cuts.csv")).unwrap();
    let csv = std::fs::read_to_string(tmp.path().join("cuts.csv")).unwrap();
    assert_eq!(csv.lines().count(), 4);
    for d in &p.drawings {
        let spec = resolve_drawing(p, d).unwrap();
        let (shape, sheet) = assembly_sheet::prepare(p, &m, &spec).unwrap();
        let path = tmp
            .path()
            .join(format!("{}.svg", d["id"].as_str().unwrap()));
        drawings::export_drawing(&shape, &sheet, &path)
            .unwrap_or_else(|e| panic!("{}: {e}", d["id"]));
        let svg = std::fs::read_to_string(path).unwrap();
        assert!(svg.contains(d["number"].as_str().unwrap()));
        if d["id"] == "side_rail_cut" {
            assert!(svg.contains(&format!("{length:.2}")));
        }
        if d["id"] == "tier_weld" {
            assert!(svg.contains("W1 TYP") && svg.contains("25 mm long"));
        }
        if d["id"] == "frame_weld" {
            assert!(svg.contains("W2 TYP") && svg.contains("all around"));
        }
    }
}

#[test]
fn welded_frame_revision_recomputes_all_joints_drawings_cuts_and_mass() {
    let mut p = project();
    qualify(&p, 600., 400.);
    apply(
        &mut p,
        &json!([
            {"op":"parameter.set","name":"frame_length","value":720},
            {"op":"parameter.set","name":"frame_width","value":460}
        ]),
    )
    .unwrap();
    qualify(&p, 720., 460.);
}

#[test]
fn mitred_blank_tip_length_matches_kernel_stock_extent_and_section_volume() {
    let mut p = project();
    p.parts[0]["features"][0]["start_miter_deg"] = json!(45);
    p.parts[0]["features"][0]["end_miter_deg"] = json!(-30);
    let m = Model::build(&p).unwrap();
    let shape = m.shape("side_rail").unwrap();
    approx(shape.volume(), area(50., 40.) * 600., 1e-4);
    let row = &fabrication::cut_list(&p, &m, "side_rail").unwrap()[0];
    approx(
        row["stock_length_mm"].as_f64().unwrap(),
        shape.bounds()[3] - shape.bounds()[0],
        1e-5,
    );
    approx(
        row["stock_length_mm"].as_f64().unwrap(),
        600. + 25. * (1. + 1. / 3_f64.sqrt()),
        1e-6,
    );
}

#[test]
fn invalid_tube_sections_and_crossed_cut_planes_fail_before_modelling() {
    for (field, value) in [
        ("wall", 20.),
        ("outside_radius", -1.),
        ("outside_radius", 20.),
        ("start_miter_deg", 90.),
        ("length", 0.),
        ("length", 1e100),
    ] {
        let mut f =
            json!({"id":"s","op":"tube_member","width":50,"height":40,"wall":3,"length":60});
        f[field] = json!(value);
        assert!(
            parts::build_part(&json!({"id":"bad","features":[f]})).is_err(),
            "{field}"
        );
    }
    let p = json!({"id":"bad","features":[{"id":"s","op":"tube_member","width":50,"height":40,"wall":3,"length":20,"start_miter_deg":45,"end_miter_deg":-45}]});
    assert!(parts::build_part(&p).is_err());
}
