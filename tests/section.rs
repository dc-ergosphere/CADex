use cadex::{
    project::{Model, Project},
    section,
};
use dxf::{Drawing, entities::EntityType, enums::Units};
use serde_json::{Value, json};
use std::{f64::consts::PI, fs, process::Command};

fn project(parts: Value, assemblies: Value) -> Value {
    json!({"format":"cadex/1","units":"mm","parts":parts,"assemblies":assemblies})
}
fn model(doc: Value) -> Model {
    let p: Project = serde_json::from_value(doc).unwrap();
    Model::build(&p).unwrap()
}
fn block() -> Value {
    json!({"id":"block","features":[{"id":"stock","op":"box","size":[20,12,10]},
    {"id":"bore","op":"holes","diameter":4,"centers":[[5,6,0]]}]})
}
fn rod() -> Value {
    json!({"id":"rod","features":[{"id":"bar","op":"cylinder","diameter":8,"length":20}]})
}
fn inspect(m: &Model, object: &str, point: [f64; 3], normal: [f64; 3]) -> (Value, Drawing) {
    let mut bytes = vec![];
    let r = section::inspect(m, object, point, normal, None, 0.01, Some(&mut bytes)).unwrap();
    let drawing = Drawing::load(&mut bytes.as_slice()).unwrap();
    assert_eq!(drawing.header.default_drawing_units, Units::Millimeters);
    (r, drawing)
}
fn num(v: &Value) -> f64 {
    v.as_f64().unwrap()
}
fn near(v: &Value, n: f64) {
    assert!((num(v) - n).abs() < 1e-6, "{v} != {n}")
}

#[test]
fn tilted_nested_bored_block_returns_exact_area_frames_and_reopenable_dxf() {
    let assemblies = json!([
        {"id":"module","instances":[{"id":"insert","ref":"block","translation":[2,3,4]}]},
        {"id":"station","instances":[{"id":"tilted","ref":"module","translation":[40,10,20],
            "rotation":{"axis":[0,1,0],"degrees":90}}]}]);
    let m = model(project(json!([block()]), assemblies));
    // Local mid-plane Z=5 is world X=49; the hole section centre maps to [49,19,13].
    let (r, d) = inspect(&m, "station", [49., 100., -30.], [1., 0., 0.]);
    near(&r["union"]["area_mm2"], 240. - 4. * PI);
    near(&r["sum_occurrence_area_mm2"], 240. - 4. * PI);
    assert_eq!(r["occurrences"][0]["occurrence"], "tilted/insert");
    assert_eq!(r["occurrences"][0]["status"], "cut");
    assert_eq!(r["origin_mm"], json!([49., 0., 0.]));
    assert_eq!(r["x_axis"], json!([0., 1., 0.]));
    assert_eq!(r["y_axis"], json!([0., 0., 1.]));
    assert_eq!(r["union"]["loops"], 2);
    assert_eq!(r["union"]["regions"][0]["loops"][1]["role"], "hole");
    let mut seen = (0, 0);
    for e in d.entities() {
        match &e.specific {
            EntityType::Circle(c) => {
                seen.0 += 1;
                assert!((c.radius - 2.).abs() < 1e-7);
                assert!((c.center.x - 19.).abs() < 1e-7 && (c.center.y - 13.).abs() < 1e-7);
            }
            EntityType::LwPolyline(p) => {
                seen.1 += 1;
                assert!(p.is_closed());
                assert_eq!(p.vertices.len(), 4);
                assert!(p.vertices.iter().all(|v| v.bulge == 0.));
                let shoelace: f64 = p
                    .vertices
                    .iter()
                    .zip(p.vertices.iter().cycle().skip(1))
                    .map(|(a, b)| a.x * b.y - a.y * b.x)
                    .sum();
                assert!((0.5 * shoelace.abs() - 240.).abs() < 1e-7);
            }
            _ => panic!("Unexpected section DXF entity"),
        }
    }
    assert_eq!(seen, (1, 1));
}

#[test]
fn closed_face_contacts_and_partial_steps_are_separate_from_cut_material() {
    let mut step = block();
    step["features"] = json!([{"id":"base","op":"box","size":[10,10,4]},
        {"id":"raised","op":"box","origin":[0,0,4],"size":[5,10,5]}]);
    let m = model(project(json!([step, rod()]), json!([])));
    let (touch, _) = inspect(&m, "block", [0., 0., 0.], [1., 1., 1.]);
    assert_eq!(touch["occurrences"][0]["status"], "touching");
    near(&touch["union"]["area_mm2"], 0.);
    let (r, _) = inspect(&m, "block", [0., 0., 4.], [0., 0., 1.]);
    near(&r["union"]["area_mm2"], 50.);
    near(&r["occurrences"][0]["coplanar_boundary_area_mm2"], 50.);
    assert_eq!(r["occurrences"][0]["status"], "cut_and_coplanar");
    for (p, n, status, boundary) in [
        ([0., 0., 0.], [0., 0., 1.], "coplanar_boundary", 16. * PI),
        ([4., 0., 5.], [1., 0., 0.], "touching", 0.),
        ([4.5, 0., 5.], [1., 0., 0.], "empty", 0.),
    ] {
        let (r, d) = inspect(&m, "rod", p, n);
        assert_eq!(r["occurrences"][0]["status"], status, "{r}");
        near(&r["occurrences"][0]["coplanar_boundary_area_mm2"], boundary);
        near(&r["union"]["area_mm2"], 0.);
        assert_eq!(d.entities().count(), 0);
    }
}

#[test]
fn union_removes_coincident_and_partially_overlapping_area_and_internal_edges() {
    let p = project(
        json!([{"id":"cube","features":[{"id":"blank","op":"box","size":[10,10,10]}]}]),
        json!([{"id":"unit","instances":[{"id":"first","ref":"cube"},{"id":"duplicate","ref":"cube"},
            {"id":"slide","ref":"cube","translation":[5,0,0]},
            {"id":"away","ref":"cube","translation":[0,0,10]}]}]),
    );
    let m = model(p);
    let (r, d) = inspect(&m, "unit", [0., 0., 5.], [0., 0., 1.]);
    near(&r["sum_occurrence_area_mm2"], 300.);
    near(&r["union"]["area_mm2"], 150.);
    near(&r["overlap_area_mm2"], 150.);
    assert_eq!(r["union"]["loops"], 1);
    assert_eq!(r["occurrences"][0]["occurrence"], "away");
    assert_eq!(r["occurrences"][0]["status"], "empty");
    assert_eq!(d.entities().count(), 1);
    let (gap, d) = inspect(&m, "unit", [0., 0., 10.], [0., 0., 1.]);
    near(&gap["union"]["area_mm2"], 0.);
    for end_face in gap["occurrences"].as_array().unwrap() {
        assert_eq!(end_face["status"], "coplanar_boundary");
        near(&end_face["coplanar_boundary_area_mm2"], 100.);
    }
    assert_eq!(d.entities().count(), 0);
}

#[test]
fn analytic_oblique_ellipse_and_half_round_arc_use_different_dxf_primitives() {
    let mut half = rod();
    half["id"] = json!("half");
    half["features"].as_array_mut().unwrap().push(json!(
        {"id":"trim","op":"box","mode":"cut","origin":[-5,-5,-1],"size":[5,10,22]}));
    let m = model(project(json!([rod(), half]), json!([])));
    let (r, d) = inspect(&m, "rod", [0., 0., 10.], [0., 1., 1.]);
    near(&r["union"]["area_mm2"], 16. * PI * 2_f64.sqrt());
    assert!(r["union"]["linearized_edges"].as_u64().unwrap() > 0);
    let drawn = match &d.entities().next().unwrap().specific {
        EntityType::LwPolyline(p) => {
            assert!(p.is_closed() && p.vertices.iter().all(|v| v.bulge == 0.));
            let area: f64 = p
                .vertices
                .iter()
                .zip(p.vertices.iter().cycle().skip(1))
                .map(|(a, b)| a.x * b.y - a.y * b.x)
                .sum();
            area.abs() * 0.5
        }
        _ => panic!("Expected chorded ellipse"),
    };
    near(&r["union"]["dxf_area_mm2"], drawn);
    assert!((drawn - 16. * PI * 2_f64.sqrt()).abs() < 0.35);
    let (cut, d) = inspect(&m, "half", [0., 0., 2.], [0., 0., 1.]);
    near(&cut["union"]["area_mm2"], 8. * PI);
    near(&cut["union"]["dxf_area_mm2"], 8. * PI);
    assert_eq!(cut["union"]["linearized_edges"], 0);
    let EntityType::LwPolyline(p) = &d.entities().next().unwrap().specific else {
        panic!("Expected circle segment")
    };
    let arc: f64 = p.vertices.iter().map(|v| 4. * v.bulge.atan()).sum();
    assert!((arc.abs() - PI).abs() < 1e-7);
}

#[test]
fn cli_handles_invalid_plane_without_overwriting_existing_output() {
    let tmp = tempfile::tempdir().unwrap();
    let p = project(json!([block()]), json!([]));
    fs::write(
        tmp.path().join("part.json"),
        serde_json::to_vec(&p).unwrap(),
    )
    .unwrap();
    fs::write(tmp.path().join("cut.dxf"), b"previous").unwrap();
    let run = |normal: &[&str], extra: &[&str]| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_cadex"));
        cmd.current_dir(tmp.path()).args([
            "section",
            "part.json",
            "block",
            "--point",
            "0",
            "0",
            "5",
            "--normal",
        ]);
        let out = cmd
            .args(normal)
            .args(extra)
            .args(["--dxf", "cut.dxf"])
            .output()
            .unwrap();
        (
            out.status.success(),
            serde_json::from_slice::<Value>(&out.stdout).unwrap(),
        )
    };
    for (n, extra) in [
        (["0", "0", "0"], vec![]),
        (["0", "0", "1"], vec!["--x-axis", "0", "0", "2"]),
    ] {
        let (ok, _) = run(&n, &extra);
        assert!(!ok);
        assert_eq!(fs::read(tmp.path().join("cut.dxf")).unwrap(), b"previous");
    }
    let (ok, v) = run(&["0", "0", "1e-300"], &["--x-axis", "0", "-1e300", "0"]);
    assert!(ok, "{v}");
    near(&v["result"]["union"]["area_mm2"], 240. - 4. * PI);
    assert_eq!(v["result"]["x_axis"], json!([0., -1., 0.]));
    assert!(Drawing::load_file(tmp.path().join("cut.dxf")).is_ok());
}

#[test]
fn installed_conveyor_pedestals_match_stock_less_the_counterbored_seat() {
    let model = model(serde_json::from_str(include_str!("../examples/conveyor.json")).unwrap());
    let (section, drawing) = inspect(&model, "conveyor", [0., -9., 0.], [0., 1., 0.]);
    // World Y=-9 maps to local depth 4 of the 8.1 mm counterbore. The
    // vertical clamp holes at local Y=7 are 3 mm away, beyond their 2.25 radius.
    let expected = 52. * 6. + 34. * 40. - PI * 14_f64.powi(2);
    let solids = section["occurrences"].as_array().unwrap();
    for (path, x) in [
        ("mechanism/drive/block_L", 0.),
        ("mechanism/takeup/block_L", 300.),
    ] {
        let body = solids
            .iter()
            .find(|item| item["occurrence"] == path)
            .unwrap();
        near(&body["area_mm2"], expected);
        near(&body["regions"][0]["centroid_uv_mm"][0], x);
        assert_eq!(body["loops"], 2);
    }
    near(&section["overlap_area_mm2"], 0.);
    assert_eq!(
        drawing.entities().count(),
        section["union"]["loops"].as_u64().unwrap() as usize
    );
}

#[test]
fn imported_multibody_product_reports_each_installed_leaf_solid() {
    let mut p = cadex::project::empty();
    cadex::project::import_step(
        &mut p,
        "stock",
        include_bytes!("fixtures/freecad-two-solids.step"),
    )
    .unwrap();
    let model = Model::build(&p).unwrap();
    let (r, drawing) = inspect(&model, "stock", [0., 0., 1.], [0., 0., 1.]);
    let records = r["occurrences"].as_array().unwrap();
    assert_eq!(records.len(), 2);
    for (record, id) in records.iter().zip(["stock_1", "stock_2"]) {
        assert_eq!(record["occurrence"], id);
        assert_eq!(record["part"], id);
        assert_eq!(record["solid_index"], 0);
    }
    assert_eq!(records[0]["status"], "cut");
    assert_eq!(records[1]["status"], "empty");
    near(&r["union"]["area_mm2"], 21.);
    assert_eq!(drawing.entities().count(), 1);
}
