use cadex::{configurations::catalog, project::Project};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn master() -> Value {
    json!({"format":"cadex/1","units":"mm","parameters":{"width":20,"height":8,"area":"width*height"},"parts":[{"id":"base","features":[{"id":"blank","op":"box","size":["width","height",4]}]}],"drawings":[{"id":"shop","ref":"base","number":["P-",{"expr":"width"}]}],"configurations":{"standard":{},"long":{"extends":"standard","parameters":{"width":40}},"large":{"extends":"long","parameters":{"height":"width/4"}}}})
}
fn run(dir: &Path, args: &[&str], ok: bool) -> Value {
    let result = Command::new(env!("CARGO_BIN_EXE_cadex"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    let row: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(result.status.success(), ok, "{args:?} -> {row}");
    assert_eq!(row["ok"], ok);
    row
}
fn write(dir: &Path, name: &str, value: &Value) {
    fs::write(dir.join(name), serde_json::to_vec(value).unwrap()).unwrap()
}

#[test]
fn independent_configuration_and_family_members_have_identical_editable_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let source = master();
    write(d, "master.json", &source);
    let original = fs::read(d.join("master.json")).unwrap();
    let list = run(d, &["configurations", "master.json", "--validate"], true);
    let settings = &list["result"]["configurations"]["large"];
    assert_eq!(
        settings["inheritance"],
        json!(["standard", "long", "large"])
    );
    assert_eq!(settings["resolved_parameters"]["area"], 400.0);
    let expected = list["result"]["master_revision"].as_str().unwrap();
    let standalone = run(
        d,
        &[
            "configure",
            "master.json",
            "large",
            "large.json",
            "--expect",
            expected,
        ],
        true,
    );
    let bytes = fs::read(d.join("large.json")).unwrap();
    let snapshot: Value = serde_json::from_slice(&bytes).unwrap();
    assert!(snapshot.get("configurations").is_none());
    assert_eq!(snapshot["parameters"]["area"], "width*height");
    assert_eq!(snapshot["parameters"]["height"], "width/4");
    let family = run(
        d,
        &[
            "package-family",
            "master.json",
            "family",
            "--expect",
            expected,
            "--manufacturing",
        ],
        true,
    );
    assert_eq!(
        family["result"]["register"]["members"]["large"]["source_revision"],
        standalone["result"]["source_revision"]
    );
    assert_eq!(
        bytes,
        fs::read(d.join("family/variants/large/design.json")).unwrap()
    );
    assert_eq!(original, fs::read(d.join("family/family.json")).unwrap());
    assert_eq!(original, fs::read(d.join("master.json")).unwrap());
    let audit = run(d, &["verify-family", "family", "--manufacturing"], true);
    assert_eq!(audit["result"]["members"].as_object().unwrap().len(), 3);
    let before = fs::read(d.join("family/variants/long/sheets/shop.pdf")).unwrap();
    assert_ne!(
        before,
        fs::read(d.join("family/variants/standard/sheets/shop.pdf")).unwrap()
    );
    fs::write(
        d.join("family/variants/long/sheets/shop.pdf"),
        b"wrong print",
    )
    .unwrap();
    let failed = run(d, &["verify-family", "family", "--manufacturing"], false);
    assert_eq!(failed["result"]["members"]["long"]["passed"], false);
    assert_eq!(failed["result"]["members"]["large"]["passed"], true);
    fs::write(d.join("family/variants/long/sheets/shop.pdf"), before).unwrap();
    fs::copy(
        d.join("family/variants/standard/design.json"),
        d.join("family/variants/long/design.json"),
    )
    .unwrap();
    let failed = run(d, &["verify-family", "family"], false);
    assert!(
        failed["result"]["members"]["long"]["error"]
            .as_str()
            .unwrap()
            .contains("Configured design")
    );
    run(
        d,
        &["configure", "master.json", "standard", "large.json"],
        false,
    );
    assert_eq!(bytes, fs::read(d.join("large.json")).unwrap());
}

#[test]
fn family_comparison_agrees_with_the_comparison_of_issued_projects() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    write(d, "master.json", &master());
    run(
        d,
        &["configure", "master.json", "standard", "before.json"],
        true,
    );
    run(d, &["configure", "master.json", "long", "after.json"], true);
    let raw = run(
        d,
        &["compare", "before.json", "after.json", "--object", "base"],
        true,
    );
    let before = raw["result"].as_object().unwrap();
    let family = run(
        d,
        &[
            "compare-configurations",
            "master.json",
            "standard",
            "long",
            "--object",
            "base",
        ],
        true,
    );
    for (field, value) in before {
        assert_eq!(&family["result"][field], value, "{field}");
    }
    assert_eq!(family["result"]["after_configuration"], "long");
}

#[test]
fn simultaneous_publishers_leave_one_complete_verifiable_family() {
    use std::process::Stdio;
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    write(d, "master.json", &master());
    let start = || {
        Command::new(env!("CARGO_BIN_EXE_cadex"))
            .args(["package-family", "master.json", "issued"])
            .current_dir(d)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let first = start();
    let second = start();
    let success = [first, second]
        .into_iter()
        .map(|p| p.wait_with_output().unwrap())
        .filter(|o| o.status.success())
        .count();
    assert_eq!(success, 1);
    let result = run(d, &["verify-family", "issued", "--manufacturing"], true);
    assert_eq!(result["result"]["members"].as_object().unwrap().len(), 3);
}

#[test]
fn a_bad_last_variant_or_stale_source_never_publishes_a_partial_family() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut project = master();
    project["configurations"]["z_bad"] = json!({"parameters":{"height":0}});
    write(d, "master.json", &project);
    let rejected = run(d, &["package-family", "master.json", "family"], false);
    assert!(rejected["error"].as_str().unwrap().contains("z_bad"));
    assert!(!d.join("family").exists());
    let stale = run(
        d,
        &[
            "configure",
            "master.json",
            "large",
            "new.json",
            "--expect",
            "stale",
        ],
        false,
    );
    assert!(stale["error"].as_str().unwrap().contains("--expect"));
    assert!(!d.join("new.json").exists());
    write(d, "master.json", &master());
    run(d, &["package-family", "master.json", "family"], true);
    run(d, &["package-family", "master.json", "family"], false);
}

#[test]
fn malformed_inheritance_overrides_and_cross_platform_aliases_report_the_specific_failure() {
    for (configs, why) in [
        (
            json!({"short":{"extends":"long"},"long":{"extends":"short"}}),
            "cycle",
        ),
        (json!({"short":{"extends":"absent"}}), "absent"),
        (json!({"long":{"parameters":{"lenght":15}}}), "lenght"),
        (json!({"left":{},"LEFT":{}}), "case-insensitive"),
        (json!({"../bad":{}}), "Invalid id"),
        (json!({"NUL":{}}), "Reserved"),
        (
            json!({"invalid":{"parameters":{"width":"height","height":"width"}}}),
            "Unresolved parameters",
        ),
    ] {
        let mut input = master();
        input["configurations"] = configs;
        let parsed: Project = serde_json::from_value(input).unwrap();
        let why_found = format!(
            "{:#}",
            catalog(&parsed).err().expect("expected invalid catalog")
        );
        assert!(why_found.contains(why), "{why_found}");
    }
}
