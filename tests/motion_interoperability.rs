use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{fs, path::Path, process::Command};

fn issue(project: &Path, assembly: &str, target: &str, folder: &Path) -> Value {
    let run = Command::new(env!("CARGO_BIN_EXE_cadex"))
        .arg("export-motion")
        .arg(project)
        .arg(assembly)
        .arg(folder)
        .args(["--target", target])
        .output()
        .unwrap();
    let reply: Value = serde_json::from_slice(&run.stdout).unwrap();
    assert_eq!(run.status.success(), reply["ok"] == true);
    reply
}

#[test]
fn both_routes_publish_the_expected_files_and_preserve_an_earlier_issue() {
    let root = tempfile::tempdir().unwrap();
    let project = Path::new("examples/xy-stage.json");
    for (target, step_name, schema) in [
        ("ap242", "mechanism.step", "AP242_MANAGED_MODEL_BASED"),
        ("inventor", "geometry.step", "AUTOMOTIVE_DESIGN"),
    ] {
        let folder = root.path().join(target);
        let response = issue(project, "xy_stage", target, &folder);
        assert_eq!(response["ok"], true, "{response}");
        let result = &response["result"];
        assert_eq!(result["verified_solids"], 22);
        assert_eq!(result["drives"], 2);
        let bytes = fs::read(folder.join(step_name)).unwrap();
        let text = std::str::from_utf8(&bytes).unwrap();
        assert!(text.contains(schema));
        assert_eq!(text.contains("SCREW_PAIR("), target == "ap242");
        let digest = format!("{:x}", Sha256::digest(&bytes));
        assert_eq!(result["sha256"][step_name], digest);
        if target == "inventor" {
            let rule = fs::read_to_string(folder.join("Build mechanism.iLogicVb")).unwrap();
            assert!(rule.to_lowercase().contains(&digest));
        }
        let second = issue(project, "xy_stage", target, &folder);
        assert_eq!(second["ok"], false);
        assert_eq!(fs::read(folder.join(step_name)).unwrap(), bytes);
    }
}

#[test]
fn exporting_a_part_as_a_mechanism_reports_an_error_before_publication() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("output");
    let reply = issue(
        Path::new("examples/xy-stage.json"),
        "x_bed",
        "ap242",
        &folder,
    );
    assert_eq!(reply["ok"], false);
    assert!(!folder.exists());
}
