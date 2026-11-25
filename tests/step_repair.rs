use base64::{Engine, engine::general_purpose::STANDARD};
use cadex::{integrity, project, step, step_repair};
use serde_json::Value;
use std::{fs, path::Path, process::Command};

const DAMAGED: &[u8] = include_bytes!("fixtures/cross_drilled_trim.step");

fn clean_block() -> Vec<u8> {
    let project:project::Project=serde_json::from_value(serde_json::json!({"format":"cadex/1","units":"mm","parts":[{"id":"block","features":[{"id":"stock","op":"box","size":[2,3,5]}]}]})).unwrap();
    let model = project::Model::build(&project).unwrap();
    let mut bytes = Vec::new();
    step::write(&model, "block", &mut bytes).unwrap();
    bytes
}

fn command(args: &[&str]) -> (bool, Value) {
    let output = Command::new(env!("CARGO_BIN_EXE_cadex"))
        .args(args)
        .output()
        .unwrap();
    (
        output.status.success(),
        serde_json::from_slice(&output.stdout).unwrap(),
    )
}

#[test]
fn public_cli_diagnoses_repairs_on_copy_and_imports_with_both_assets() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("incoming.step");
    fs::write(&input, DAMAGED).unwrap();
    let i = input.to_str().unwrap();
    let project_path = dir.path().join("design.json");
    let p = project_path.to_str().unwrap();
    let bundle = dir.path().join("checked");
    let out = bundle.to_str().unwrap();

    let (ok, diagnosis) = command(&["diagnose-step", i]);
    assert!(ok, "{diagnosis}");
    let first = &diagnosis["result"]["solids"][0];
    assert_eq!(first["valid"], false);
    assert!(!first["trim_issues"].as_array().unwrap().is_empty());
    assert!(!first["topology_issues"].as_array().unwrap().is_empty());
    assert!(!command(&["inspect-step", i]).0);
    assert!(!command(&["repair-step", i, out, "--max-deviation-mm", "0.00001"]).0);
    assert!(!bundle.exists());
    let (ok, reply) = command(&["repair-step", i, out, "--max-deviation-mm", "0.004"]);
    assert!(ok, "{reply}");
    assert_eq!(fs::read(bundle.join("source.step")).unwrap(), DAMAGED);
    let report: Value =
        serde_json::from_slice(&fs::read(bundle.join("repair.json")).unwrap()).unwrap();
    assert_eq!(
        report["source_sha256"],
        diagnosis["result"]["source_sha256"]
    );
    assert!(
        report["continuous_3d_edge_control_bound_mm"]
            .as_f64()
            .unwrap()
            < 0.004
    );
    assert!(report["step_translation_edge_bound_mm"].as_f64().unwrap() < 1e-7);
    assert_eq!(report["changed_3d_edges"].as_array().unwrap().len(), 1);
    assert!(
        command(&[
            "inspect-step",
            bundle.join("repaired.step").to_str().unwrap()
        ])
        .0
    );
    assert!(!command(&["repair-step", i, out, "--max-deviation-mm", "0.004"]).0);
    assert!(!command(&["repair-step", i, i, "--max-deviation-mm", "0.004"]).0);
    assert_eq!(fs::read(&input).unwrap(), DAMAGED);

    assert!(command(&["init", p]).0);
    let pristine = fs::read(&project_path).unwrap();
    assert!(!command(&["import-step", p, "cross", i]).0);
    assert!(
        !command(&[
            "import-step",
            p,
            "cross",
            i,
            "--repair-within-mm",
            "0.00001"
        ])
        .0
    );
    assert_eq!(fs::read(&project_path).unwrap(), pristine);
    let (ok, imported) = command(&["import-step", p, "cross", i, "--repair-within-mm", "0.004"]);
    assert!(ok, "{imported}");
    let project = cadex::json_io::project(&fs::read(&project_path).unwrap()).unwrap();
    let record = &project.parts[0]["step_import"];
    let source = record["source_asset"].as_str().unwrap();
    let checked = record["step_asset"].as_str().unwrap();
    assert_ne!(source, checked);
    assert_eq!(
        STANDARD.decode(&project.step_assets[source]).unwrap(),
        DAMAGED
    );
    assert_eq!(
        checked,
        record["repair"]["repaired_sha256"].as_str().unwrap()
    );
    assert_eq!(source, record["repair"]["source_sha256"].as_str().unwrap());
    assert!(command(&["validate", p]).0);
    let mut edited = project.clone();
    edited.step_assets.remove(source);
    assert!(project::Model::build(&edited).is_err());
    edited
        .step_assets
        .insert(source.to_owned(), STANDARD.encode(b"replaced original"));
    assert!(project::Model::build(&edited).is_err());
}

#[test]
fn exact_straight_curve_with_a_c0_knot_fails_the_boolean_quality_gate() {
    // The box edge has collinear cubic controls and an interior triple knot.
    // It passes geometric B-rep validity even though OCCT reports C0.
    let source = include_bytes!("fixtures/flat-c0-box.step");
    let diag = step_repair::diagnose(source).unwrap();
    assert_eq!(diag["valid"], true);
    let row = &diag["solids"][0];
    assert_eq!(row["boolean_continuity_ok"], false);
    assert!(
        row["boolean_continuity_error"]
            .as_str()
            .unwrap()
            .contains("C0 edge")
    );
    let err = step_repair::repair(source, 0.001)
        .err()
        .expect("C0 must be reported");
    assert!(format!("{err:#}").contains("C0 edge"));
}

#[test]
fn valid_file_and_its_product_metadata_survive_as_identical_bytes() {
    let data = clean_block();
    let checked = step_repair::repair(&data, 0.).unwrap();
    assert_eq!(checked.step, data);
    assert_eq!(
        checked.report["source_sha256"],
        checked.report["repaired_sha256"]
    );
    let mut doc = project::empty();
    assert!(step_repair::import(&mut doc, "block", &data, 0.).is_ok());
    assert_eq!(doc.step_assets.len(), 1);
    assert!(step_repair::repair(&data, -0.01).is_err());
    assert!(step_repair::repair(&data, f64::NAN).is_err());
    assert!(step_repair::repair(b"not STEP", 0.1).is_err());
}

#[test]
fn unsupported_files_and_concurrent_output_reservations_do_not_publish_partial_bundles() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("part.step");
    let text = String::from_utf8(DAMAGED.to_vec())
        .unwrap()
        .replace("\r\n", "\n");
    let multiple = text.replacen(
        "ENDSEC;\nEND-ISO-10303-21;",
        "#999999 = GEOMETRIC_SET('design datum',(#6));\nENDSEC;\nEND-ISO-10303-21;",
        1,
    );
    assert_ne!(text, multiple);
    // A shallow cone changes the host radius by just 0.0014 mm over 14 mm.
    // Geometric proximity within the user's cap cannot substitute for the
    // pair of cylindrical supports required by the intersection method.
    let conical = text.replace(
        "CYLINDRICAL_SURFACE('',#201,12.)",
        "CONICAL_SURFACE('',#201,12.,0.0001)",
    );
    assert_ne!(text, conical);
    let refused = step_repair::repair(conical.as_bytes(), 0.004)
        .err()
        .expect("conical support");
    assert!(
        refused
            .to_string()
            .contains("two distinct cylindrical supports"),
        "{refused:#}"
    );
    assert!(step_repair::repair(multiple.as_bytes(), 0.004).is_err());
    let ambiguous = step_repair::repair(DAMAGED, 30.)
        .err()
        .expect("two branches inside 30 mm");
    assert!(
        ambiguous.to_string().contains("ambiguous branches"),
        "{ambiguous:#}"
    );
    // One valid solid makes a quick, byte-identical atomic-publication race.
    let bytes = clean_block();
    fs::write(&input, &bytes).unwrap();
    let out = dir.path().join("shared");
    let success = std::thread::scope(|scope| {
        let a = scope.spawn(|| step_repair::write_bundle(&input, &out, 0.).is_ok());
        let b = scope.spawn(|| step_repair::write_bundle(&input, &out, 0.).is_ok());
        usize::from(a.join().unwrap()) + usize::from(b.join().unwrap())
    });
    assert_eq!(success, 1);
    assert_eq!(fs::read(out.join("source.step")).unwrap(), bytes);
    assert_eq!(fs::read(out.join("repaired.step")).unwrap(), bytes);
    assert_eq!(fs::read_dir(out).unwrap().count(), 3);
}

#[test]
#[ignore = "FreeCAD downstream Boolean QA, provide CADEX_FREECAD_PYTHON and CADEX_HOLDER_STEP"]
fn freecad_deep_checks_hold_on_repaired_holder_and_its_project_step_export() {
    let executable = std::env::var_os("CADEX_FREECAD_PYTHON")
        .expect("Set CADEX_FREECAD_PYTHON to FreeCAD's Python executable");
    let original = std::env::var("CADEX_HOLDER_STEP")
        .expect("Set CADEX_HOLDER_STEP to the original union holder.STEP");
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("model.json");
    let shop = dir.path().join("shop.step");
    let copy = dir.path().join("copy");
    assert!(
        command(&[
            "repair-step",
            &original,
            copy.to_str().unwrap(),
            "--max-deviation-mm",
            "0.001"
        ])
        .0
    );
    assert!(command(&["init", project.to_str().unwrap()]).0);
    assert!(
        command(&[
            "import-step",
            project.to_str().unwrap(),
            "holder",
            &original,
            "--repair-within-mm",
            "0.001"
        ])
        .0
    );
    assert!(
        command(&[
            "export",
            project.to_str().unwrap(),
            "holder",
            shop.to_str().unwrap()
        ])
        .0
    );
    let negative = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/flat-c0-box.step");
    let qa = Command::new(executable)
        .arg("-c")
        .arg(
            r#"
import sys, FreeCAD, Part
for name in sys.argv[1:3]:
    s = Part.read(name).Solids[0]
    assert s.isValid() and len(s.Faces) == 37 and len(s.Edges) == 95
    s.check(True)
bad = Part.read(sys.argv[3]).Solids[0]
assert bad.isValid()
try:
    bad.check(True)
except ValueError as exc:
    assert "GeomAbs_C0" in str(exc), str(exc)
else:
    raise AssertionError("External Boolean checker missed the C0 control")
"#,
        )
        .arg(copy.join("repaired.step"))
        .arg(shop)
        .arg(negative)
        .output()
        .unwrap();
    assert!(
        qa.status.success(),
        "{}",
        String::from_utf8_lossy(&qa.stderr)
    );
}

#[test]
#[ignore = "optional external original SolidWorks holder, provide CADEX_HOLDER_STEP"]
fn original_solidworks_holder_keeps_all_37_supports_and_rejects_an_insufficient_budget() {
    let path = std::env::var_os("CADEX_HOLDER_STEP")
        .expect("Set CADEX_HOLDER_STEP to the original union holder.STEP");
    let data = fs::read(Path::new(&path)).unwrap();
    let diagnosis = step_repair::diagnose(&data).unwrap();
    assert_eq!(
        diagnosis["source_sha256"],
        "efa2d8237709419e179536a1a9eda02bf13b96ea3f897e23c92889d26295c8ac"
    );
    assert_eq!(
        diagnosis["solids"][0]["trim_issues"]
            .as_array()
            .unwrap()
            .len(),
        16
    );
    assert!(step_repair::repair(&data, 0.0007).is_err());
    let result = step_repair::repair(&data, 0.001).unwrap();
    let r = result.report;
    assert_eq!(r["changed_3d_edges"].as_array().unwrap().len(), 4);
    assert_eq!(r["uv_only_relations"], 12);
    assert_eq!(r["boolean_continuity_ok"], true);
    assert_eq!(r["reopened_measurements"]["faces"], 37);
    assert_eq!(r["reopened_measurements"]["edges"], 95);
    let measured = r["sampled_surface_deviation"]["source_to_reopened"]["maximum_mm"]
        .as_f64()
        .unwrap();
    assert!(measured > 0.00086 && measured < 0.00088);
    assert!(r["continuous_3d_edge_control_bound_mm"].as_f64().unwrap() < 0.00088);
    assert!(integrity::validate(&step::read_solids(&result.step).unwrap()[0]).is_ok());
}
