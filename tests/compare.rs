use cadex::compare;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, path::Path, process::Command};

fn compare(a: &Value, b: &Value, object: Option<&str>) -> Value {
    compare::report(
        &serde_json::to_vec(a).unwrap(),
        &serde_json::to_vec(b).unwrap(),
        object,
    )
    .unwrap()
}
fn run(dir: &Path, args: &[&str], ok: bool) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_cadex"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(out.status.success(), ok, "{v}");
    assert_eq!(v["ok"], ok, "{v}");
    v
}
fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn plate() -> Value {
    serde_json::from_slice(include_bytes!("../examples/plate.json")).unwrap()
}

#[test]
fn relocated_hole_changes_material_and_exported_sheet_without_changing_the_envelope() {
    let dir = tempfile::tempdir().unwrap();
    let a = plate();
    let mut b = a.clone();
    b["parts"][0]["features"][1]["centers"][1][0] = json!(75);
    for (name, document) in [("before", &a), ("after", &b)] {
        fs::write(
            dir.path().join(format!("{name}.json")),
            serde_json::to_vec(document).unwrap(),
        )
        .unwrap();
        run(
            dir.path(),
            &[
                "export",
                &format!("{name}.json"),
                "plate_detail",
                &format!("{name}.svg"),
            ],
            true,
        );
    }
    let r = run(dir.path(), &["compare", "before.json", "after.json"], true);
    let report = &r["result"];
    let geom = &report["definitions"]["plate"]["geometry"];
    assert_eq!(
        report["definitions"]["plate"]["features"]["by_id"]["bolt_pattern"]["fields"],
        json!(["centers"])
    );
    assert_eq!(geom["evidence"], "different_material", "{geom}");
    assert_eq!(geom["changed_measurements"], json!([]));
    let cylinder = std::f64::consts::PI * 3.3_f64.powi(2) * 8.;
    for key in ["added_material_mm3", "removed_material_mm3"] {
        assert!(
            (geom[key].as_f64().unwrap() - cylinder).abs() < 1e-6,
            "{geom}"
        );
    }
    let sheet = &report["drawings"]["plate_detail"];
    assert_eq!(sheet["change"], "render_changed");
    for name in ["before", "after"] {
        assert_eq!(
            sheet[name]["svg_sha256"],
            sha(&fs::read(dir.path().join(format!("{name}.svg"))).unwrap())
        );
    }
}

fn line() -> Value {
    json!({"format":"cadex/1","units":"mm","parameters":{"width":100,"margin":4},
        "parts":[
            {"id":"roller","parameters":{"length":"width+margin"},"features":[{"id":"shaft","op":"cylinder","length":"length","diameter":10}]},
            {"id":"spacer","features":[{"id":"ring","op":"cylinder","length":2,"diameter":12}],
             "purchase":{"manufacturer":"Example","part_number":"S2","description":"Spacer blank"}},
            {"id":"cap","source":{"ref":"spacer"},"features":[]},
            {"id":"unused","features":[{"id":"stock","op":"box","size":[1,1,1]}]}],
        "assemblies":[
            {"id":"end","instances":[{"id":"spacer","ref":"spacer"},{"id":"cap","ref":"cap","translation":[0,0,2]}]},
            {"id":"line","instances":[{"id":"roller","ref":"roller"},{"id":"left","ref":"end"},
                {"id":"right","ref":"end","translation":[0,0,{"expr":"width+margin"}]}]}],
        "drawings":[{"id":"roller_detail","ref":"roller","title":"Roller"}],
        "checks":[{"id":"face_width","ref":"roller","metric":"z_mm","expected":{"expr":"length"}}]})
}

#[test]
fn width_revision_propagates_local_values_and_physical_occurrences_by_path() {
    let a = line();
    let mut b = a.clone();
    b["parameters"]["width"] = json!(150);
    b["parts"].as_array_mut().unwrap().reverse();
    b["assemblies"].as_array_mut().unwrap().reverse();
    b["assemblies"][0]["instances"]
        .as_array_mut()
        .unwrap()
        .reverse();
    let r = compare(&a, &b, Some("line"));
    assert_eq!(r["project_parameters"]["width"]["after"]["value"], 150.);
    assert_eq!(
        r["definitions"]["roller"]["parameters"]["length"]["before"]["value"],
        104.
    );
    assert_eq!(
        r["definitions"]["roller"]["parameters"]["length"]["after"]["value"],
        154.
    );
    assert_eq!(
        r["definitions"]["roller"]["geometry"]["evidence"],
        "different_measurements"
    );
    for key in ["spacer", "cap", "unused"] {
        assert!(r["definitions"].get(key).is_none(), "{r}");
    }
    let placed = r["occurrences"]["line"].as_object().unwrap();
    assert_eq!(placed.len(), 3, "{placed:?}");
    for key in ["right", "right/spacer", "right/cap"] {
        assert_eq!(placed[key]["change"], "moved");
        assert_eq!(placed[key]["translation_delta_mm"], json!([0., 0., 50.]));
    }
    assert_eq!(r["bom"], json!({}));
    assert_eq!(r["drawings"]["roller_detail"]["change"], "render_changed");
    let p = compare(&a, &b, Some("cap"));
    assert_eq!(p["definitions_examined"], 2);
    assert_eq!(p["definitions"], json!({}));
    assert_eq!(p["occurrences"]["line"].as_object().unwrap().len(), 1);
    assert_eq!(
        p["occurrences"]["line"]["right/cap"]["translation_delta_mm"],
        json!([0., 0., 50.])
    );
    assert_eq!(p["drawings"], json!({}));
}

#[test]
fn add_remove_replace_and_purchase_changes_remain_attributable() {
    let a = line();
    let mut b = a.clone();
    b["parts"][1]["purchase"]["part_number"] = json!("S-02");
    b["parts"][3]["id"] = json!("new_shim");
    let rows = b["assemblies"][0]["instances"].as_array_mut().unwrap();
    rows[1]["ref"] = json!("new_shim");
    rows.push(json!({"id":"washer","ref":"spacer","translation":[0,0,6]}));
    let r = compare(&a, &b, None);
    assert_eq!(r["definitions"]["unused"]["change"], "removed");
    assert_eq!(r["definitions"]["new_shim"]["change"], "added");
    assert_eq!(
        r["definitions"]["spacer"]["geometry"]["evidence"],
        "same_brep_encoding"
    );
    assert_eq!(r["occurrences"]["line"]["left/cap"]["change"], "replaced");
    assert_eq!(r["occurrences"]["line"]["left/washer"]["change"], "added");
    assert_eq!(r["bom"]["line"]["spacer"]["before"]["quantity"], 2);
    assert_eq!(r["bom"]["line"]["spacer"]["after"]["quantity"], 4);
    assert_eq!(
        r["bom"]["line"]["spacer"]["after"]["purchase"]["part_number"],
        "S-02"
    );
    assert_eq!(
        compare(&b, &a, Some("line"))["occurrences"]["line"]["right/washer"]["change"],
        "removed"
    );
    assert_eq!(
        compare(&a, &b, Some("new_shim"))["definitions"]["new_shim"]["change"],
        "added"
    );
    assert!(
        compare::report(
            &serde_json::to_vec(&a).unwrap(),
            &serde_json::to_vec(&b).unwrap(),
            Some("absent")
        )
        .is_err()
    );
}

#[test]
fn tolerances_apply_to_rigid_poses_and_report_compacts_equal_designs() {
    let a = line();
    let mut b = a.clone();
    b["parts"].as_array_mut().unwrap().reverse();
    let same = compare(&a, &b, None);
    for key in [
        "definitions",
        "occurrences",
        "drawings",
        "project_parameters",
        "bom",
        "checks",
    ] {
        assert_eq!(same[key], json!({}), "{key}: {same}");
    }
    for (shift, angle, moved) in [(5e-7, 5e-8, false), (2e-6, 0., true), (0., 2e-7, true)] {
        b["assemblies"][1]["instances"][1]["translation"] = json!([shift, 0, 0]);
        b["assemblies"][1]["instances"][1]["rotation"] = json!({"axis":[0,0,1],"degrees":angle});
        let r = compare(&a, &b, Some("line"));
        assert_eq!(r["occurrences"]["line"].get("left").is_some(), moved, "{r}");
    }
}

#[test]
fn history_file_bytes_identify_snapshots_and_bad_sheets_keep_other_evidence() {
    let dir = tempfile::tempdir().unwrap();
    let mut old = vec![0xef, 0xbb, 0xbf];
    old.extend(serde_json::to_vec_pretty(&plate()).unwrap());
    let p = dir.path().join("plate.json");
    fs::write(&p, &old).unwrap();
    fs::write(
        dir.path().join("edit.json"),
        br#"[{"op":"parameter.set","part":"plate","name":"width","value":130}]"#,
    )
    .unwrap();
    run(dir.path(), &["apply", "plate.json", "edit.json"], true);
    let history = format!("plate.json.cadex-history/{}", sha(&old));
    let new = fs::read(&p).unwrap();
    let r = run(
        dir.path(),
        &["compare", &history, "plate.json", "--object", "plate"],
        true,
    );
    assert_eq!(r["result"]["before_revision"], sha(&old));
    assert_eq!(r["result"]["after_revision"], sha(&new));
    assert_eq!(fs::read(dir.path().join(history)).unwrap(), old);
    assert_eq!(fs::read(p).unwrap(), new);
    let mut bad = plate();
    bad["drawings"][0]["callouts"][0]["bore_center"] = json!([1000, 1000]);
    let report = compare(&plate(), &bad, None);
    assert_eq!(report["drawings"]["plate_detail"]["change"], "inconclusive");
    assert!(report["drawings"]["plate_detail"]["after"]["render_error"].is_string());
    assert_eq!(report["definitions"], json!({}));
}
