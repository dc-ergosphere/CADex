use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn cmd(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_cadex"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}
fn result(output: Output, ok: bool) -> Value {
    let stdout = String::from_utf8(output.stdout).unwrap();
    let v: Value = serde_json::from_str(&stdout).unwrap_or_else(|e| panic!("{e}: {stdout}"));
    assert_eq!(output.status.success(), ok, "{v}");
    assert_eq!(v["ok"], ok, "{v}");
    v["result"].clone()
}

#[test]
fn example_file_retains_bundled_bytes_and_the_reported_revision() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let args = ["example", "inspection-vise", "--output", "new/master.json"];
    let r = result(cmd(d, &args), true);
    let path = d.join("new/master.json");
    assert_eq!(
        fs::read(&path).unwrap(),
        include_bytes!("../examples/inspection-vise.json")
    );
    assert_eq!(
        result(cmd(d, &["inspect", "new/master.json"]), true)["revision"],
        r["revision"]
    );
    fs::write(&path, b"hand-edited source").unwrap();
    result(cmd(d, &args), false);
    assert_eq!(fs::read(&path).unwrap(), b"hand-edited source");
}

#[test]
fn revised_note_and_full_size_cut_profile_follow_the_same_plate() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let mut plate: Value =
        serde_json::from_slice(include_bytes!("../examples/plate.json")).unwrap();
    plate["drawings"][0]["notes"] = json!([["Face to ",{"expr":"thickness"}," mm thick."]]);
    fs::write(dir.join("part.json"), serde_json::to_vec(&plate).unwrap()).unwrap();
    fs::write(
        dir.join("edit.json"),
        include_bytes!("../examples/widen-plate.json"),
    )
    .unwrap();
    for (height, width) in [(8, 100), (12, 140)] {
        if height == 12 {
            result(cmd(dir, &["apply", "part.json", "edit.json"]), true);
        }
        result(
            cmd(dir, &["export", "part.json", "plate_detail", "sheet.svg"]),
            true,
        );
        assert!(
            fs::read_to_string(dir.join("sheet.svg"))
                .unwrap()
                .contains(&format!("Face to {height}.00 mm thick."))
        );
        let output = result(
            cmd(
                dir,
                &[
                    "profile",
                    "part.json",
                    "plate",
                    "cut.dxf",
                    "--point",
                    "22",
                    "22",
                    &height.to_string(),
                    "--normal",
                    "0",
                    "0",
                    "1",
                ],
            ),
            true,
        );
        let profile = &output["profile"];
        assert_eq!(profile["circles"], 4);
        let area = f64::from(width) * 60.0 - 4.0 * std::f64::consts::PI * 3.3_f64.powi(2);
        assert!((profile["dxf_area_mm2"].as_f64().unwrap() - area).abs() < 1e-5);
    }
    let good = fs::read(dir.join("cut.dxf")).unwrap();
    result(
        cmd(
            dir,
            &[
                "profile",
                "part.json",
                "plate",
                "cut.dxf",
                "--point",
                "10",
                "10",
                "12",
            ],
        ),
        false,
    );
    assert_eq!(fs::read(dir.join("cut.dxf")).unwrap(), good);
}

#[test]
fn preview_commit_failure_and_stale_revision() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(
        dir.join("part.json"),
        include_bytes!("../examples/plate.json"),
    )
    .unwrap();
    fs::write(
        dir.join("batch.json"),
        include_bytes!("../examples/widen-plate.json"),
    )
    .unwrap();
    let old = fs::read(dir.join("part.json")).unwrap();
    let inspect = result(cmd(dir, &["inspect", "part.json"]), true);
    let rev = inspect["revision"].as_str().unwrap();
    let r = result(
        cmd(dir, &["apply", "part.json", "batch.json", "--preview"]),
        true,
    );
    assert!((r["measurements"]["plate"]["size_mm"][0].as_f64().unwrap() - 140.).abs() < 1e-5);
    assert_eq!(fs::read(dir.join("part.json")).unwrap(), old);
    result(
        cmd(
            dir,
            &["apply", "part.json", "batch.json", "--revision", rev],
        ),
        true,
    );
    let saved = fs::read(dir.join("part.json")).unwrap();
    assert_ne!(saved, old);
    result(
        cmd(
            dir,
            &["apply", "part.json", "batch.json", "--revision", rev],
        ),
        false,
    );
    let bad = json!([{"op":"parameter.set","part":"plate","name":"thickness","value":-1}]);
    fs::write(dir.join("batch.json"), bad.to_string()).unwrap();
    result(cmd(dir, &["apply", "part.json", "batch.json"]), false);
    assert_eq!(fs::read(dir.join("part.json")).unwrap(), saved);
    result(cmd(dir, &["validate", "part.json"]), true);
}

#[test]
fn package_real_files_and_validate_hashes() {
    use sha2::{Digest, Sha256};
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let original = [
        b"\xef\xbb\xbf \r\n".as_slice(),
        include_bytes!("../examples/plate.json").as_slice(),
    ]
    .concat();
    fs::write(dir.join("plate.json"), &original).unwrap();
    let result_value = result(cmd(dir, &["package", "plate.json", "out"]), true);
    let manifest = &result_value["manifest"];
    assert_eq!(manifest["views"]["plate"], "views/plate.html");
    let viewer = fs::read_to_string(dir.join("out/views/plate.html")).unwrap();
    assert!(viewer.contains("data-render-mode=\"wireframe\"") && viewer.contains("const data="));
    assert_eq!(fs::read(dir.join("out/design.json")).unwrap(), original);
    assert_eq!(
        manifest["source_revision"],
        manifest["sha256"]["design.json"]
    );
    let packed_revision = result(cmd(dir, &["inspect", "out/design.json"]), true);
    assert_eq!(packed_revision["revision"], manifest["source_revision"]);
    for (name, hash) in manifest["sha256"].as_object().unwrap() {
        let bytes = fs::read(dir.join("out").join(name)).unwrap();
        assert_eq!(
            format!("{:x}", Sha256::digest(bytes)),
            hash.as_str().unwrap()
        );
    }
    assert!(
        fs::read(dir.join("out/sheets/plate_detail.pdf"))
            .unwrap()
            .starts_with(b"%PDF-")
    );
    assert!(
        fs::read_to_string(dir.join("out/models/plate.step"))
            .unwrap()
            .contains("MANIFOLD_SOLID_BREP")
    );
    result(cmd(dir, &["package", "plate.json", "out"]), false);
    for ext in ["glb", "stl", "html"] {
        let path = format!("plate.{ext}");
        result(cmd(dir, &["export", "plate.json", "plate", &path]), true);
        assert!(fs::metadata(dir.join(path)).unwrap().len() > 100);
    }
}

#[test]
fn duplicate_keys_rejected_in_project_and_command_files() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let ambiguous =
        br#"{"format":"cadex/1","units":"mm","parameters":{"width":20,"\u0077idth":200}}"#;
    fs::write(dir.join("p.json"), ambiguous).unwrap();
    for name in ["inspect", "validate"] {
        let out = cmd(dir, &[name, "p.json"]);
        assert!(String::from_utf8_lossy(&out.stdout).contains("Duplicate JSON key"));
        result(out, false);
    }
    let original = include_bytes!("../examples/plate.json");
    fs::write(dir.join("p.json"), original).unwrap();
    fs::write(
        dir.join("batch.json"),
        br#"[{"op":"parameter.set","part":"plate","name":"width","value":90,"value":55}]"#,
    )
    .unwrap();
    let out = cmd(dir, &["apply", "p.json", "batch.json"]);
    assert!(String::from_utf8_lossy(&out.stdout).contains("Duplicate JSON key"));
    result(out, false);
    assert_eq!(fs::read(dir.join("p.json")).unwrap(), original);
    result(cmd(dir, &["init", "p.json"]), false);
    assert_eq!(fs::read(dir.join("p.json")).unwrap(), original);
}

#[test]
fn argument_errors_use_json_and_help_keeps_human_output() {
    let tmp = tempfile::tempdir().unwrap();
    let missing = cmd(tmp.path(), &["validate"]);
    assert_eq!(missing.status.code(), Some(2));
    result(missing, false);
    let help = cmd(tmp.path(), &["--help"]);
    assert!(help.status.success() && String::from_utf8_lossy(&help.stdout).contains("Usage:"));
}

#[test]
fn failed_late_drawing_preserves_export_and_leaves_no_partial_package() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let mut p: Value = serde_json::from_slice(include_bytes!("../examples/plate.json")).unwrap();
    p["drawings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"bad_sheet","ref":"plate","paper":"unsupported"}));
    fs::write(dir.join("p.json"), p.to_string()).unwrap();
    fs::write(dir.join("out.pdf"), b"previous drawing").unwrap();
    result(
        cmd(dir, &["export", "p.json", "bad_sheet", "out.pdf"]),
        false,
    );
    assert_eq!(fs::read(dir.join("out.pdf")).unwrap(), b"previous drawing");
    result(cmd(dir, &["package", "p.json", "package"]), false);
    assert!(!dir.join("package").exists());
    assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
}

#[test]
fn import_step_preserves_portability_and_accepts_downstream_edits() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(
        dir.join("seed.json"),
        include_bytes!("../examples/plate.json"),
    )
    .unwrap();
    result(
        cmd(dir, &["export", "seed.json", "plate", "vendor.step"]),
        true,
    );
    result(cmd(dir, &["init", "machined.json"]), true);
    result(
        cmd(
            dir,
            &["import-step", "machined.json", "vendor", "vendor.step"],
        ),
        true,
    );
    fs::remove_file(dir.join("vendor.step")).unwrap();
    let add_hole = json!([{"op":"feature.append","part":"vendor","feature":{"op":"holes","id":"center","diameter":5,"centers":[[50,30,0]]}}]);
    fs::write(dir.join("cut.json"), add_hole.to_string()).unwrap();
    result(cmd(dir, &["apply", "machined.json", "cut.json"]), true);
    let shape = result(cmd(dir, &["measure", "machined.json", "vendor"]), true);
    assert_eq!(shape["cylindrical_faces"].as_array().unwrap().len(), 5);
    assert_eq!(
        result(
            cmd(dir, &["probe", "machined.json", "vendor", "50", "30", "4"]),
            true
        )["inside"],
        false
    );
}

#[test]
fn racing_revision_edits_have_exactly_one_winner() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(dir.join("p.json"), include_bytes!("../examples/plate.json")).unwrap();
    fs::write(
        dir.join("batch.json"),
        include_bytes!("../examples/widen-plate.json"),
    )
    .unwrap();
    let revision = result(cmd(dir, &["inspect", "p.json"]), true)["revision"]
        .as_str()
        .unwrap()
        .to_owned();
    let run = || {
        cmd(
            dir,
            &["apply", "p.json", "batch.json", "--revision", &revision],
        )
    };
    let (a, b) = std::thread::scope(|s| {
        let child = s.spawn(run);
        (run(), child.join().unwrap())
    });
    assert_ne!(a.status.success(), b.status.success());
    result(cmd(dir, &["validate", "p.json"]), true);
}

#[test]
fn step_assembly_preserves_named_definitions_instances_and_nested_positions() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(
        dir.join("p.json"),
        include_bytes!("../examples/fixture.json"),
    )
    .unwrap();
    result(
        cmd(
            dir,
            &["export", "p.json", "inspection_fixture", "fixture.step"],
        ),
        true,
    );
    let file = fs::read_to_string(dir.join("fixture.step")).unwrap();
    assert_eq!(file.matches("NEXT_ASSEMBLY_USAGE_OCCURRENCE(").count(), 6);
    assert_eq!(file.matches("MANIFOLD_SOLID_BREP(").count(), 4);
    for name in [
        "inspection_fixture",
        "loaded_nest",
        "locator_pin",
        "fixture_base",
        "locating_nest",
        "check_disc",
    ] {
        assert_eq!(
            file.matches(&format!("PRODUCT('{name}','{name}'")).count(),
            1
        );
    }
    for name in ["pin_L", "pin_R", "upper", "base", "nest", "disc"] {
        assert!(
            file.lines()
                .any(|s| s.contains("NEXT_ASSEMBLY_USAGE_OCCURRENCE")
                    && s.contains(&format!("'{name}'")))
        );
    }
    let measure = result(cmd(dir, &["inspect-step", "fixture.step"]), true);
    assert_eq!(measure["solids"], 5);
    assert!((measure["volume_mm3"].as_f64().unwrap() - 85914.23592022).abs() < 1e-4);
}

#[test]
fn restore_keeps_exact_revision_bytes_and_recovers_an_invalid_working_copy() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let name = "fixture.json";
    let original = include_bytes!("../examples/plate.json");
    fs::write(dir.join(name), original).unwrap();
    let rev = result(cmd(dir, &["inspect", name]), true)["revision"]
        .as_str()
        .unwrap()
        .to_owned();
    fs::write(
        dir.join("batch.json"),
        include_bytes!("../examples/widen-plate.json"),
    )
    .unwrap();
    let new_rev = result(cmd(dir, &["apply", name, "batch.json"]), true)["revision"]
        .as_str()
        .unwrap()
        .to_owned();
    let snapshots = result(cmd(dir, &["history", name]), true);
    assert_eq!(snapshots["snapshots"][0]["revision"], rev);
    result(
        cmd(dir, &["restore", name, &rev, "--revision", &rev]),
        false,
    );
    result(cmd(dir, &["restore", name, &rev, "--preview"]), true);
    assert_eq!(
        result(cmd(dir, &["inspect", name]), true)["revision"],
        new_rev
    );
    result(
        cmd(dir, &["restore", name, &rev, "--revision", &new_rev]),
        true,
    );
    assert_eq!(fs::read(dir.join(name)).unwrap(), original);
    fs::write(dir.join(name), b"{broken").unwrap();
    result(cmd(dir, &["restore", name, &new_rev]), true);
    assert_eq!(
        result(cmd(dir, &["inspect", name]), true)["revision"],
        new_rev
    );
    fs::write(
        dir.join(format!("{name}.cadex-history")).join(&rev),
        b"corrupt",
    )
    .unwrap();
    result(cmd(dir, &["restore", name, &rev]), false);
    assert_eq!(
        result(cmd(dir, &["inspect", name]), true)["revision"],
        new_rev
    );
}
