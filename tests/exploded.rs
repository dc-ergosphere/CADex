use cadex::{
    assembly_sheet, exploded,
    project::{self, Model, Project},
};
use serde_json::{Value, json};
use std::{fs, process::Command};

#[test]
fn repeated_drawing_definitions_require_an_occurrence_and_express_offsets_in_root_axes() {
    let mut p = fixture();
    p.assemblies.push(json!({"id":"twins","instances":[
        {"id":"west","ref":"inspection_fixture"},
        {"id":"east","ref":"inspection_fixture","rotation":{"axis":[1,0,0],"degrees":90},"translation":[300,0,0]}
    ]}));
    let m = Model::build(&p).unwrap();
    let r = exploded::report(&p, &m, "twins").unwrap();
    assert!(exploded::select(&r, "installation_sheet", None).is_err());
    let east = exploded::select(&r, "installation_sheet", Some("east")).unwrap();
    let v = east.layout.offsets["east/upper/disc"];
    close(v[0], 0.);
    close(v[1], -34.);
    close(v[2], 0.);
    assert!(
        east.layout
            .balloons
            .iter()
            .all(|b| b.path.starts_with("east/"))
    );
    assert!(!east.layout.offsets.contains_key("west/upper/disc"));
}

fn fixture() -> Project {
    serde_json::from_str(include_str!("../examples/fixture.json")).unwrap()
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} vs {b}");
}

#[test]
fn ordered_balloons_project_to_the_same_drawing_witness_and_native_face() {
    let p = fixture();
    let m = Model::build(&p).unwrap();
    let root = "inspection_fixture";
    let installed = m.shape(root).unwrap().bounds();
    let report = exploded::report(&p, &m, root).unwrap();
    let preset = exploded::select(&report, "installation_sheet", None).unwrap();
    assert_eq!(preset.layout.offsets["upper/disc"], [0., 0., 34.]);
    let sheet = p
        .drawings
        .iter()
        .find(|d| d["id"] == "installation_sheet")
        .unwrap();
    let (shape, printed) =
        assembly_sheet::prepare(&p, &m, &project::resolve_drawing(&p, sheet).unwrap()).unwrap();
    assert!(shape.bounds()[5] > installed[5] + 20.);
    for (b, printed) in preset
        .layout
        .balloons
        .iter()
        .zip(printed["balloons"].as_array().unwrap())
    {
        let delta = preset
            .layout
            .offsets
            .get(&b.path)
            .copied()
            .unwrap_or_default();
        let placed: [f64; 3] = std::array::from_fn(|k| b.installed_mm[k] + delta[k]);
        assert_eq!(printed["view"], "front");
        close(printed["anchor"][0].as_f64().unwrap(), placed[0]);
        close(printed["anchor"][1].as_f64().unwrap(), placed[2]);
        assert_eq!(printed["item"], b.item);
        let hit =
            cadex::inspection::surface(&m, root, Some(&b.path), b.installed_mm, 1e-5).unwrap();
        assert!(
            hit["matches"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["face_index"] == b.face_index)
        );
    }
    assert_eq!(installed, m.shape(root).unwrap().bounds());
}

#[test]
fn nested_assembly_vectors_rotate_and_invalid_sheet_does_not_remove_the_other_presets() {
    let mut p: Project = serde_json::from_str(include_str!("../examples/xy-stage.json")).unwrap();
    p.drawings
        .push(json!({"id":"unresolved","ref":"xy_stage","exploded":{"absent":[1,2,3]}}));
    let m = Model::build(&p).unwrap();
    let report = exploded::report(&p, &m, "xy_stage").unwrap();
    let nested = exploded::select(&report, "y_build", Some("slide/upper")).unwrap();
    let expected = exploded::report(
        &p,
        &m,
        p.drawings.iter().find(|s| s["id"] == "y_build").unwrap()["ref"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        exploded::select(&expected, "y_build", None)
            .unwrap()
            .layout
            .offsets["keeper_left"],
        [-12., 0., 28.]
    );
    let delta = nested.layout.offsets["slide/upper/keeper_left"];
    close(delta[0], 0.);
    close(delta[1].abs(), 12.);
    close(delta[2], 28.);
    assert_eq!(report.exploded_warnings.len(), 1);
    assert!(report.exploded_warnings[0].contains("absent"));
    assert!(exploded::select(&report, "y_build", Some("absent")).is_err());
}

#[test]
fn capture_supports_displaced_cut_and_partial_separation_with_atomic_failure() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path();
    fs::write(
        base.join("project.json"),
        include_bytes!("../examples/fixture.json"),
    )
    .unwrap();
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_cadex"))
            .current_dir(base)
            .args(args)
            .output()
            .unwrap();
        let json: Value = serde_json::from_slice(&out.stdout).unwrap();
        (out.status.success(), json)
    };
    let args = [
        "capture",
        "project.json",
        "inspection_fixture",
        "out.png",
        "--explode",
        "installation_sheet",
        "--separation",
        "50",
        "--width",
        "320",
        "--height",
        "240",
    ];
    let (ok, out) = run(&args);
    assert!(ok, "{out}");
    let data = &out["result"]["capture"]["exploded"];
    assert_eq!(data["offsets_mm"]["upper/disc"], json!([0., 0., 17.]));
    assert_eq!(data["balloons"].as_array().unwrap().len(), 4);
    let b = &data["balloons"][0];
    close(
        b["displayed_mm"][2].as_f64().unwrap() - b["installed_mm"][2].as_f64().unwrap(),
        17.,
    );
    let png = fs::read(base.join("out.png")).unwrap();
    for (idx, val) in [(5, "missing"), (7, "120")] {
        let mut invalid = args;
        invalid[idx] = val;
        let (ok, _) = run(&invalid);
        assert!(!ok);
        assert_eq!(fs::read(base.join("out.png")).unwrap(), png);
    }
    let z = format!("z={}", b["displayed_mm"][2].as_f64().unwrap());
    let (ok, out) = run(&[
        "capture",
        "project.json",
        "inspection_fixture",
        "cut.png",
        "--explode",
        "installation_sheet",
        "--separation",
        "50",
        "--occurrence",
        "upper/disc",
        "--section",
        &z,
    ]);
    assert!(ok, "{out}");
    let areas = &out["result"]["capture"]["section"]["cut_area_by_occurrence_mm2"];
    assert!(areas["upper/disc"].as_f64().unwrap() > 400.);
    assert_eq!(
        out["result"]["capture"]["occurrences"],
        json!(["upper/disc"])
    );
}
