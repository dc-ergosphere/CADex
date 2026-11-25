use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, path::Path, process::Command};

fn cli(dir: &Path, args: &[&str], success: bool) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_cadex"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    let envelope: Value =
        serde_json::from_slice(&output.stdout).unwrap_or_else(|e| panic!("{args:?}: {e}"));
    assert_eq!(output.status.success(), success, "{args:?}: {envelope}");
    assert_eq!(envelope["ok"], success);
    envelope["result"].clone()
}
fn save(path: &Path, v: &Value) {
    fs::write(path, serde_json::to_vec_pretty(v).unwrap()).unwrap();
}
fn load(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}
fn package(dir: &Path, project: &Value) {
    save(&dir.join("design.json"), project);
    cli(dir, &["package", "design.json", "kit"], true);
}
fn verify(dir: &Path, manufacturing: bool, success: bool) -> Value {
    let mut args = vec!["verify-package", "kit"];
    if manufacturing {
        args.push("--manufacturing");
    }
    cli(dir, &args, success)
}
fn issue(r: &Value, section: &str, code: &str, target: &str) -> bool {
    r[section]["discrepancies"]
        .as_array()
        .unwrap()
        .iter()
        .any(|i| i["code"] == code && i["target"].as_str().unwrap().contains(target))
}
fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[test]
fn verifies_routed_tube_json_csv_and_ordered_blank_against_source() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let spec = json!({"format":"cadex/1","units":"mm","parts":[{"id":"line","features":[
        {"id":"stock","op":"bent_tube","outer_diameter":8,"wall":1,"stations":[[0,0,0],[50,0,0],[50,70,0],[50,70,60]],"bend_radii":[12,16]}]}],
        "assemblies":[{"id":"stand","instances":[{"id":"leg","ref":"line"}]}],
        "drawings":[{"id":"line_detail","ref":"line","number":"TEST-1"}]});
    package(dir, &spec);
    verify(dir, true, true);
    let kit = dir.join("kit");
    let mut manifest = load(&kit.join("manifest.json"));
    for name in ["bends/line.json", "bends/line.csv", "cuts/stand.csv"] {
        let path = kit.join(name);
        let original = fs::read(&path).unwrap();
        let corrupt = String::from_utf8(original.clone())
            .unwrap()
            .replace("TEST-1", "OTHER-2");
        assert_ne!(original, corrupt.as_bytes());
        fs::write(&path, &corrupt).unwrap();
        manifest["sha256"][name] = json!(sha(corrupt.as_bytes()));
        save(&kit.join("manifest.json"), &manifest);
        let report = verify(dir, true, false);
        assert_eq!(report["integrity"]["status"], "passed");
        assert_eq!(report["manufacturing"]["status"], "failed");
        fs::write(&path, &original).unwrap();
        manifest["sha256"][name] = json!(sha(&original));
        save(&kit.join("manifest.json"), &manifest);
    }
    let original_source = fs::read(dir.join("design.json")).unwrap();
    cli(
        dir,
        &[
            "bend-schedule",
            "design.json",
            "stand",
            "--csv",
            "design.json",
        ],
        false,
    );
    assert_eq!(fs::read(dir.join("design.json")).unwrap(), original_source);
    let mut invalid = spec;
    invalid["parts"][0]["features"][0]["bend_radii"] = json!([100, 100]);
    save(&dir.join("invalid.json"), &invalid);
    fs::write(dir.join("prior.csv"), "known setup").unwrap();
    cli(
        dir,
        &[
            "bend-schedule",
            "invalid.json",
            "stand",
            "--csv",
            "prior.csv",
        ],
        false,
    );
    assert_eq!(
        fs::read_to_string(dir.join("prior.csv")).unwrap(),
        "known setup"
    );
}

#[test]
fn reads_legacy_step_housing_and_supplemental_files_without_modifying_them() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    let mut p = cadex::project::empty();
    cadex::project::import_step(
        &mut p,
        "source",
        include_bytes!("fixtures/freecad-two-solids.step"),
    )
    .unwrap();
    p.assemblies.clear();
    p.parts.truncate(1);
    p.parts[0]["id"] = json!("legacy_housing");
    p.drawings = vec![json!({"id":"housing_sheet","ref":"legacy_housing"})];
    package(dir, &serde_json::to_value(p).unwrap());
    let kit = dir.join("kit");
    let mut manifest = load(&kit.join("manifest.json"));
    manifest["cadex_version"] = json!("1.0.1");
    manifest["viewer_cadex_version"] = json!("1.1.0");
    fs::create_dir(kit.join("source")).unwrap();
    for (name, source) in [
        ("source/legacy housing.STEP", "models/legacy_housing.step"),
        ("Housing - drawings.pdf", "sheets/housing_sheet.pdf"),
    ] {
        let bytes = fs::read(kit.join(source)).unwrap();
        fs::write(kit.join(name), &bytes).unwrap();
        manifest["sha256"][name] = json!(sha(&bytes));
    }
    fs::write(kit.join("shop's receiving notes.txt"), "Arrived at dock 2").unwrap();
    save(&kit.join("manifest.json"), &manifest);
    let snapshot = fs::read(kit.join("manifest.json")).unwrap();
    let r = verify(dir, true, true);
    assert_eq!(r["manufacturing"]["status"], "passed");
    assert_eq!(fs::read(kit.join("manifest.json")).unwrap(), snapshot);
    fs::write(kit.join("Housing - drawings.pdf"), "different").unwrap();
    assert!(issue(
        &verify(dir, false, false),
        "integrity",
        "hash_mismatch",
        "Housing - drawings.pdf"
    ));
    manifest
        .as_object_mut()
        .unwrap()
        .remove("viewer_cadex_version");
    manifest["cadex_version"] = json!("1.0.0");
    manifest.as_object_mut().unwrap().remove("views");
    manifest["sha256"]
        .as_object_mut()
        .unwrap()
        .remove("views/legacy_housing.html");
    fs::remove_file(kit.join("views/legacy_housing.html")).unwrap();
    fs::copy(
        kit.join("sheets/housing_sheet.pdf"),
        kit.join("Housing - drawings.pdf"),
    )
    .unwrap();
    save(&kit.join("manifest.json"), &manifest);
    verify(dir, true, true);
}

#[test]
fn tampering_and_removed_hashes_fail_even_if_declarations_were_deleted() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    package(
        dir,
        &serde_json::from_slice(include_bytes!("../examples/plate.json")).unwrap(),
    );
    let kit = dir.join("kit");
    let mut m = load(&kit.join("manifest.json"));
    let models = m["validation"]["objects"].as_array().unwrap();
    let model = format!("models/{}.step", models[0].as_str().unwrap());
    let root = m["views"]
        .as_object()
        .unwrap()
        .keys()
        .next()
        .unwrap()
        .to_owned();
    let view = m["views"][&root].as_str().unwrap().to_owned();
    let sheet = m["drawing_coverage"][&root][0].as_str().unwrap().to_owned();
    fs::write(kit.join(&model), "modified model").unwrap();
    fs::remove_file(kit.join(format!("sheets/{sheet}.pdf"))).unwrap();
    m["sha256"].as_object_mut().unwrap().remove(&view);
    m["views"].as_object_mut().unwrap().remove(&root);
    m["drawing_coverage"][&root] = json!([]);
    m["source_revision"] = json!("0".repeat(64));
    save(&kit.join("manifest.json"), &m);
    let r = verify(dir, true, false);
    for (code, target) in [
        ("hash_mismatch", model.as_str()),
        ("unreadable_file", &format!("{sheet}.pdf")),
        ("missing_hash", view.as_str()),
        ("source_revision", "design.json"),
        ("inventory_mismatch", "manifest.views"),
        ("inventory_mismatch", "manifest.drawing_coverage"),
    ] {
        assert!(issue(&r, "integrity", code, target), "{r}");
    }
    assert!(issue(
        &r,
        "manufacturing",
        "missing_verified_drawing",
        &root
    ));
}

#[test]
fn distinguishes_declared_inventory_from_installation_and_purchase_coverage() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    let mut p: Value = serde_json::from_slice(include_bytes!("../examples/fixture.json")).unwrap();
    p["drawings"]
        .as_array_mut()
        .unwrap()
        .retain(|s| s["id"] != "pin_sheet");
    package(dir, &p);
    assert_eq!(
        verify(dir, false, true)["manufacturing"]["status"],
        "not_requested"
    );
    let r = verify(dir, true, false);
    assert_eq!(r["integrity"]["status"], "passed");
    assert!(issue(
        &r,
        "manufacturing",
        "missing_shop_drawing",
        "locator_pin"
    ));

    let d2 = tempfile::tempdir().unwrap();
    let dir = d2.path();
    let bought = "motor";
    let top = "station";
    let p = json!({"format":"cadex/1","units":"mm","parts":[
        {"id":"case","features":[{"id":"stock","op":"box","size":[5,6,4]}]},
        {"id":"rotor","features":[{"id":"shaft","op":"cylinder","diameter":2,"length":5}]},
        {"id":"pad","features":[{"id":"stock","op":"box","size":[20,10,2]}]}
    ],"assemblies":[
        {"id":"motor","purchase":{"manufacturer":"Maker, Inc","part_number":"N-2","description":"Nested, \"complete\""},
          "instances":[{"id":"case","ref":"case"},{"id":"shaft","ref":"rotor","translation":[2,2,4]}]},
        {"id":"station","instances":[{"id":"first","ref":"motor"},{"id":"second","ref":"motor","translation":[12,0,0]},
          {"id":"pad","ref":"pad","translation":[0,0,-2]}]}
    ],"drawings":[{"id":"pad_shop","ref":"pad"},{"id":"install","ref":"station"}]});
    package(dir, &p);
    verify(dir, true, true);
    let kit = dir.join("kit");
    let path = format!("bom/{top}.csv");
    let old = fs::read_to_string(kit.join(&path)).unwrap();
    let modified = old.replace(&format!("{bought},2,"), &format!("{bought},3,"));
    assert_ne!(old, modified);
    fs::write(kit.join(&path), &modified).unwrap();
    let mut m = load(&kit.join("manifest.json"));
    m["sha256"][&path] = json!(sha(modified.as_bytes()));
    save(&kit.join("manifest.json"), &m);
    let r = verify(dir, true, false);
    assert_eq!(r["integrity"]["status"], "passed");
    assert!(issue(&r, "manufacturing", "incorrect_field", bought));
}

#[test]
fn rejects_escaping_paths_and_an_intermediate_link_without_reading_its_target() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    package(
        dir,
        &serde_json::from_slice(include_bytes!("../examples/plate.json")).unwrap(),
    );
    let kit = dir.join("kit");
    let outside = dir.join("outside");
    fs::create_dir(&outside).unwrap();
    let secret = b"the hash of these external bytes must not be returned";
    fs::write(outside.join("data"), secret).unwrap();
    fs::create_dir(kit.join("docs")).unwrap();
    let link = kit.join("docs/shared");
    #[cfg(windows)]
    {
        let out = Command::new("cmd")
            .current_dir(dir)
            .args(["/d", "/c", "mklink", "/J", r"kit\docs\shared", "outside"])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    let mut m = load(&kit.join("manifest.json"));
    for name in [
        "docs/shared/data",
        "../outside/data",
        "C:/outside/data",
        "notes.txt:secret",
        "docs\\shared\\data",
    ] {
        m["sha256"][name] = json!("0".repeat(64));
    }
    save(&kit.join("manifest.json"), &m);
    let r = verify(dir, false, false);
    assert!(issue(
        &r,
        "integrity",
        "unreadable_file",
        "docs/shared/data"
    ));
    assert!(issue(&r, "integrity", "invalid_path", "../outside/data"));
    assert!(!r.to_string().contains(&sha(secret)));
    #[cfg(windows)]
    fs::remove_dir(link).unwrap();
    #[cfg(unix)]
    fs::remove_file(link).unwrap();
}

#[test]
fn audit_rejects_rehashed_flat_and_cut_schedules_that_disagree_with_source() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    let mut bracket: Value =
        serde_json::from_slice(include_bytes!("../examples/sheet-bracket.json")).unwrap();
    package(dir, &bracket);
    let kit = dir.join("kit");
    let schedule = "flats/sensor_bracket.json";
    let mut altered = load(&kit.join(schedule));
    altered["length_mm"] = json!(12.5);
    save(&kit.join(schedule), &altered);
    let mut manifest = load(&kit.join("manifest.json"));
    manifest["sha256"][schedule] = json!(sha(&fs::read(kit.join(schedule)).unwrap()));
    save(&kit.join("manifest.json"), &manifest);
    let r = verify(dir, true, false);
    assert_eq!(r["integrity"]["status"], "passed");
    assert!(issue(&r, "manufacturing", "flat_report", "sensor_bracket"));

    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    bracket["parts"][0]["features"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"pocket","op":"box",
        "mode":"cut","origin":[2,2,-1],"size":[1,1,4]}));
    package(dir, &bracket);
    let r = verify(dir, true, false);
    assert_eq!(r["integrity"]["status"], "passed");
    assert!(issue(
        &r,
        "manufacturing",
        "unmapped_flat",
        "sensor_bracket"
    ));

    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    package(
        dir,
        &serde_json::from_slice(include_bytes!("../examples/welded_frame.json")).unwrap(),
    );
    let kit = dir.join("kit");
    let cut = "cuts/machine_frame.csv";
    let mut rows = csv::Reader::from_path(kit.join(cut)).unwrap();
    let header = rows.headers().unwrap().clone();
    let length = header.iter().position(|c| c == "stock_length_mm").unwrap();
    let mut writer = csv::Writer::from_writer(Vec::new());
    writer.write_record(&header).unwrap();
    for (i, record) in rows.records().enumerate() {
        let row = record.unwrap();
        writer
            .write_record(
                row.iter()
                    .enumerate()
                    .map(|(j, val)| if i == 0 && j == length { "0.25" } else { val }),
            )
            .unwrap();
    }
    drop(rows);
    let bytes = writer.into_inner().unwrap();
    fs::write(kit.join(cut), &bytes).unwrap();
    let mut m = load(&kit.join("manifest.json"));
    m["sha256"][cut] = json!(sha(&bytes));
    save(&kit.join("manifest.json"), &m);
    let r = verify(dir, true, false);
    assert_eq!(r["integrity"]["status"], "passed");
    assert!(issue(
        &r,
        "manufacturing",
        "incorrect_field",
        "cuts/machine_frame.csv"
    ));
    m["sha256"].as_object_mut().unwrap().remove(cut);
    fs::remove_file(kit.join(cut)).unwrap();
    save(&kit.join("manifest.json"), &m);
    assert!(issue(
        &verify(dir, false, false),
        "integrity",
        "missing_hash",
        cut
    ));
}
