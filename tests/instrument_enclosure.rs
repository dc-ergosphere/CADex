use serde_json::{Value, json};
use std::{fs, process::Command};

#[test]
fn enclosure_revision_rebuilds_both_forming_schedules_and_audits_installed_parts() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(
        dir.join("design.json"),
        include_bytes!("../examples/instrument-enclosure.json"),
    )
    .unwrap();
    fs::write(
        dir.join("deepen.json"),
        include_bytes!("../examples/deepen-enclosure.json"),
    )
    .unwrap();
    let invoke = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_cadex"))
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stdout)
        );
        serde_json::from_slice::<Value>(&output.stdout).unwrap()["result"].clone()
    };
    let first = invoke(&["flat", "design.json", "chassis", "form"]);
    let original = fs::read(dir.join("design.json")).unwrap();
    fs::write(
        dir.join("too_short.json"),
        br#"[{"op":"parameter.set","name":"case_depth","value":70}]"#,
    )
    .unwrap();
    let failed = Command::new(env!("CARGO_BIN_EXE_cadex"))
        .args(["apply", "design.json", "too_short.json"])
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stdout).contains("piercing crosses"));
    assert_eq!(fs::read(dir.join("design.json")).unwrap(), original);
    invoke(&["apply", "design.json", "deepen.json"]);
    invoke(&["package", "design.json", "release"]);
    invoke(&["verify-package", "release", "--manufacturing"]);
    let read = |path: &str| {
        serde_json::from_slice::<Value>(&fs::read(dir.join("release").join(path)).unwrap()).unwrap()
    };
    let manifest = read("manifest.json");
    for id in ["chassis", "lid"] {
        assert_eq!(
            manifest["flat_patterns"][id],
            json!({"exported":true,"feature":"form"})
        );
        assert!(manifest["sha256"][format!("flats/{id}.dxf")].is_string());
        assert!(manifest["sha256"][format!("flats/{id}.json")].is_string());
    }
    assert_eq!(manifest["flat_patterns"].as_object().unwrap().len(), 2);
    let deep = read("flats/chassis.json");
    let dimension = |v: &Value, k: &str| v[k].as_f64().unwrap();
    assert!((dimension(&deep, "width_mm") - dimension(&first, "width_mm") - 25.).abs() < 1e-7);
    assert_eq!(
        deep["bends"][0]["bend_allowance_mm"],
        first["bends"][0]["bend_allowance_mm"]
    );
    assert_eq!(deep["punches"][8], first["punches"][8]); // The front panel stays fixed.
    assert_eq!(deep["bends"].as_array().unwrap().len(), 4);
    let checks = manifest["validation"]["checks"].as_array().unwrap();
    let measured = |id: &str| {
        checks.iter().find(|r| r["id"] == id).unwrap()["actual"]
            .as_f64()
            .unwrap()
    };
    assert_eq!(measured("no_material_overlap"), 0.);
    assert_eq!(measured("total_solids"), 14.);
    assert!((measured("skirt_to_chassis") - 0.8).abs() < 1e-5);
}
