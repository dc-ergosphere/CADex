use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn part(hole: f64) -> Value {
    json!({"format":"cadex/1","units":"mm","parts":[
        {"id":"plate","features":[
        {"id":"blank","op":"box","size":[40,30,8]},
        {"id":"pilot","op":"holes","diameter":4,"centers":[[hole,12,0]]}]}]})
}
fn run(dir: &Path, object: &str, output: &str, extra: &[&str], success: bool) -> Value {
    let p = Command::new(env!("CARGO_BIN_EXE_cadex"))
        .current_dir(dir)
        .args(["compare-material", "a.json", "b.json", object, output])
        .args(extra)
        .output()
        .unwrap();
    let result: Value = serde_json::from_slice(&p.stdout).unwrap();
    assert_eq!(p.status.success(), success, "{result}");
    result
}
fn inputs(dir: &Path, a: &Value, b: &Value) {
    for (name, project) in [("a.json", a), ("b.json", b)] {
        fs::write(dir.join(name), serde_json::to_vec_pretty(project).unwrap()).unwrap();
    }
}
fn near(value: &Value, target: f64) {
    assert!(
        (value.as_f64().unwrap() - target).abs() < 1e-5,
        "{value} differs from {target}"
    );
}

#[test]
fn offset_hole_preserves_total_volume_but_adds_and_removes_two_distinct_cylinders() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    inputs(d, &part(8.), &part(28.));
    let b = run(d, "plate", "review", &[], true)["result"].clone();
    assert_eq!(
        b,
        serde_json::from_slice::<Value>(&fs::read(d.join("review/report.json")).unwrap()).unwrap()
    );
    let regions = &b["regions"];
    let hole = 32. * std::f64::consts::PI;
    near(&regions["added"]["volume_mm3"], hole);
    near(&regions["removed"]["volume_mm3"], hole);
    near(&regions["retained"]["volume_mm3"], 9600. - 2. * hole);
    near(&b["before_volume_mm3"], 9600. - hole);
    near(&b["after_volume_mm3"], 9600. - hole);
    for (name, x) in [("added", 8.), ("removed", 28.)] {
        let file = regions[name]["step"][0]["file"].as_str().unwrap();
        let bytes = fs::read(d.join("review").join(file)).unwrap();
        let shape = cadex::step::read_solids(&bytes).unwrap().remove(0);
        assert!((shape.center().x - x).abs() < 1e-7);
        assert!((shape.volume() - hole).abs() < 1e-6);
    }
    let html = fs::read_to_string(d.join("review/comparison.html")).unwrap();
    assert!(html.contains("\"regionStyles\""));
    assert!(html.contains("\"Retained\":{\"color\":[176,184,185],\"visible\":false}"));
    assert!(html.contains("\"Added\":{\"color\":[61,155,213],\"visible\":true}"));
    let old = fs::read(d.join("review/report.json")).unwrap();
    run(d, "plate", "review", &[], false);
    assert_eq!(old, fs::read(d.join("review/report.json")).unwrap());
}

#[test]
fn unchanged_disjoint_and_missing_parts_have_no_spurious_region_files() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let a = part(6.);
    inputs(d, &a, &a);
    let same = run(d, "plate", "same", &[], true)["result"].clone();
    assert_eq!(same["regions"]["added"]["solids"], 0);
    assert_eq!(same["regions"]["removed"]["solids"], 0);
    assert_eq!(same["regions"]["retained"]["solids"], 1);
    assert!(!d.join("same/added-001.step").exists());
    let mut renamed = a.clone();
    renamed["parts"][0]["id"] = json!("renamed");
    inputs(d, &a, &renamed);
    for (part, only) in [("plate", "removed"), ("renamed", "added")] {
        let r = run(d, part, part, &[], true)["result"].clone();
        assert_eq!(r["regions"][only]["solids"], 1);
        assert_eq!(r["regions"]["retained"]["solids"], 0);
    }
    let failed = run(d, "absent", "bad", &[], false);
    assert!(failed["error"].as_str().unwrap().contains("absent"));
    assert!(!d.join("bad").exists());
}

#[test]
fn comparing_an_installed_leaf_accounts_for_its_translation_and_replacement() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut a = part(6.);
    a["parts"][0]["features"] = json!([{"id":"stock","op":"box","size":[8,4,3]}]);
    a["assemblies"] =
        json!([{"id":"jig","instances":[{"id":"shoe","ref":"plate","translation":[20,5,0]}]}]);
    let mut b = a.clone();
    b["parts"][0]["id"] = json!("new_shoe");
    b["assemblies"][0]["instances"][0]["ref"] = json!("new_shoe");
    b["assemblies"][0]["instances"][0]["translation"] = json!([24, 5, 0]);
    inputs(d, &a, &b);
    let r = run(d, "jig", "posed", &["--occurrence", "shoe"], true)["result"].clone();
    assert_eq!(r["coordinate_system"], "assembly");
    assert_eq!(r["before_part"], "plate");
    assert_eq!(r["after_part"], "new_shoe");
    for name in ["added", "removed", "retained"] {
        near(&r["regions"][name]["volume_mm3"], 48.);
    }
    b["assemblies"][0]["instances"][0]["translation"] = json!([-40, 5, 0]);
    inputs(d, &a, &b);
    let disjoint = run(d, "jig", "separate", &["--occurrence", "shoe"], true);
    assert_eq!(disjoint["result"]["regions"]["retained"]["solids"], 0);
    run(d, "jig", "wrong", &[], false);
    assert!(!d.join("wrong").exists());
}

fn deviation(d: &Path, extra: &[&str], ok: bool) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_cadex"))
        .current_dir(d)
        .args(["surface-deviation", "a.json", "b.json", "plate"])
        .args(extra)
        .output()
        .unwrap();
    let body: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output.status.success(), ok, "{body}");
    body
}

#[test]
fn trimmed_boundary_deviation_measures_inner_material_and_respects_both_directions() {
    let temp = tempfile::tempdir().unwrap();
    let d = temp.path();
    let cube = |side: f64, offset: f64| {
        json!({"format":"cadex/1","units":"mm","parts":[{
        "id":"plate","features":[{"id":"body","op":"box","origin":[offset,offset,offset],"size":[side,side,side]}]}]})
    };
    inputs(d, &cube(10., 0.), &cube(8., 1.));
    let data = deviation(d, &["--face-grid", "3", "--edge-intervals", "4"], true);
    let r = &data["result"];
    assert_eq!(r["sampling"]["global_upper_bound"], false);
    near(&r["before_to_after"]["maximum_observed_mm"], 3_f64.sqrt());
    near(&r["after_to_before"]["maximum_observed_mm"], 1.);
    near(&r["after_to_before"]["mean_observed_mm"], 1.);
    for dir in ["before_to_after", "after_to_before"] {
        let s = &r[dir];
        assert_eq!(s["samples"], 8 + 12 * 3 + 6 * 9);
        assert_eq!(s["faces_without_grid_samples"], 0);
        let witness = &s["worst_sample"];
        let delta = (0..3)
            .map(|k| {
                (witness["source_mm"][k].as_f64().unwrap()
                    - witness["target_mm"][k].as_f64().unwrap())
                .powi(2)
            })
            .sum::<f64>()
            .sqrt();
        near(&s["maximum_observed_mm"], delta);
    }
    inputs(d, &cube(8., 1.), &cube(8., 1.));
    near(
        &deviation(d, &[], true)["result"]["largest_observed_mm"],
        0.,
    );
    assert!(
        deviation(d, &["--face-grid", "0"], false)["error"]
            .as_str()
            .unwrap()
            .contains("positive")
    );
}

#[test]
fn a_pierced_face_is_sampled_only_inside_its_trimmed_boundary() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let holed = part(10.);
    let mut plain = holed.clone();
    plain["parts"][0]["features"].as_array_mut().unwrap().pop();
    inputs(d, &plain, &holed);
    let detail = deviation(d, &["--face-grid", "7"], true);
    // Midway through this 8 mm part a cylindrical wall sample lies 4 mm
    // from either original planar face. The other direction never exceeds
    // the 2 mm hole radius, even when its face samples fall in the opening.
    near(
        &detail["result"]["after_to_before"]["maximum_observed_mm"],
        4.,
    );
    assert!(
        detail["result"]["before_to_after"]["maximum_observed_mm"]
            .as_f64()
            .unwrap()
            <= 2. + 1e-6
    );
}
