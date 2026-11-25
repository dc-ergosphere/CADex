use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};
fn cli(dir: &Path, args: &[&str]) -> (bool, Value) {
    let out = Command::new(env!("CARGO_BIN_EXE_cadex"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    let v = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&out.stderr)));
    (out.status.success(), v)
}
fn input() -> Value {
    json!({
    "format":"cadex/1","units":"mm","parts":[{"id":"block","parameters":{"w":40},"features":[
      {"id":"base","op":"box","size":["w",20,8]},
      {"id":"bore","op":"holes","diameter":5,"centers":[[10,10,0]]}]}],
    "drawings":[{"id":"detail","ref":"block","title":"Sample block","number":"LAB-42","revision":"A",
       "paper":"A3","overall_dimensions":false,"precision":2,
       "dimensions":[{"view":"front","axis":"x","from":[0,0],"to":[{"expr":"w"},0],"at":-6,
         "inspection":{"id":"W","description":"Width","method":"Micrometer, across ends","lower_deviation":-0.1,"upper_deviation":0.05}}],
       "radial_dimensions":[{"view":"top","kind":"diameter","center":[10,10],"anchor":[12.5,10],"offset_mm":[5,-9],
         "inspection":{"id":"D","description":"Pilot","lower_deviation":0,"upper_deviation":0.04}}]}]})
}
fn write_source(dir: &Path, p: &Value) {
    fs::write(dir.join("p.json"), serde_json::to_vec_pretty(p).unwrap()).unwrap()
}
fn records(dir: &Path, edit: impl FnOnce(&mut Vec<csv::StringRecord>)) {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .from_path(dir.join("issued/readings.csv"))
        .unwrap();
    let mut data: Vec<_> = reader.records().collect::<Result<_, _>>().unwrap();
    edit(&mut data);
    let mut writer = csv::Writer::from_path(dir.join("actual.csv")).unwrap();
    for row in data {
        writer.write_record(&row).unwrap()
    }
    writer.flush().unwrap()
}
fn set(row: &mut csv::StringRecord, i: usize, value: &str) {
    *row = row
        .iter()
        .enumerate()
        .map(|(j, txt)| if i == j { value } else { txt })
        .collect()
}
#[test]
fn issuance_readings_boundaries_provenance_and_reissue() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let mut p = input();
    write_source(dir, &p);
    let issue = |name: &str| cli(dir, &["inspection-form", "p.json", "detail", name]);
    let report = || {
        cli(
            dir,
            &["inspection-report", "p.json", "detail", "actual.csv"],
        )
    };
    let (ok, first) = issue("issued");
    assert!(ok, "{first}");
    let plan = &first["result"]["plan"];
    assert_eq!(
        plan["characteristics"][0]["provenance"],
        "drawing projection"
    );
    assert_eq!(
        plan["characteristics"][1]["provenance"],
        "native cylindrical face"
    );
    assert_eq!(plan["characteristics"][1]["upper_limit"], 5.04);
    assert!(dir.join("issued/inspection.pdf").is_file());
    let drawing =
        String::from_utf8_lossy(&fs::read(dir.join("issued/drawing.pdf")).unwrap()).into_owned();
    assert!(drawing.contains("40.00 +0.05/-0.1 [W]") && drawing.contains("5.00 +0.04/+0 [D]"));
    let original = fs::read(dir.join("issued/readings.csv")).unwrap();
    assert!(!issue("issued").0);
    assert_eq!(fs::read(dir.join("issued/readings.csv")).unwrap(), original);
    records(dir, |_| {});
    let (ok, empty) = report();
    assert!(!ok);
    assert_eq!(empty["result"]["missing"], 2);
    records(dir, |r| {
        let i = r[0].iter().position(|s| s == "reading").unwrap();
        set(&mut r[2], i, "39.9");
        set(&mut r[3], i, "5.0400");
    });
    let (ok, pass) = report();
    assert!(ok, "{pass}");
    assert_eq!(pass["result"]["in_tolerance"], 2);
    records(dir, |r| {
        let i = r[0].iter().position(|s| s == "reading").unwrap();
        set(&mut r[2], i, "40.0500000000000000001");
        r.remove(3);
    });
    let (ok, fail) = report();
    assert!(!ok);
    assert_eq!(fail["result"]["out_of_tolerance"], 1);
    assert_eq!(fail["result"]["characteristics"][0]["side"], "high");
    assert_eq!(fail["result"]["characteristics"][1]["status"], "missing");
    records(dir, |r| {
        let i = r[0].iter().position(|s| s == "upper_limit").unwrap();
        set(&mut r[3], i, "6");
    });
    assert!(
        report().1["error"]
            .as_str()
            .unwrap()
            .contains("differ from the issued")
    );
    records(dir, |r| r.push(r[2].clone()));
    assert!(
        report().1["error"]
            .as_str()
            .unwrap()
            .contains("Duplicate reading")
    );
    records(dir, |_| {});
    p["parts"][0]["parameters"]["w"] = json!(44);
    p["drawings"][0]["revision"] = json!("B");
    p["drawings"][0]["dimensions"][0]["inspection"]["upper_deviation"] = json!(0.02);
    write_source(dir, &p);
    assert!(
        report().1["error"]
            .as_str()
            .unwrap()
            .contains("Stale source revision")
    );
    let (ok, second) = issue("reissued");
    assert!(ok, "{second}");
    let plan2 = &second["result"]["plan"];
    assert_ne!(plan2["source_revision"], plan["source_revision"]);
    assert_eq!(plan2["characteristics"][0]["nominal"], 44.);
    assert_eq!(plan2["characteristics"][0]["upper_limit"], 44.02);
}
#[test]
fn bad_tags_do_not_issue_partial_forms() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    for (case, text) in [
        ("duplicate", "Duplicate inspection"),
        ("tolerance", "separate tolerance"),
        ("reverse", "lower deviation exceeds"),
        ("location", "must belong"),
    ] {
        let mut p = input();
        let d = &mut p["drawings"][0];
        match case {
            "duplicate" => d["radial_dimensions"][0]["inspection"]["id"] = json!("W"),
            "tolerance" => d["dimensions"][0]["tolerance"] = json!("+/-0.3"),
            "reverse" => d["dimensions"][0]["inspection"]["lower_deviation"] = json!(0.5),
            _ => d["callouts"] = json!([{"inspection":{}}]),
        }
        write_source(dir, &p);
        let (ok, data) = cli(dir, &["inspection-form", "p.json", "detail", "broken"]);
        assert!(
            !ok && data["error"].as_str().unwrap().contains(text),
            "{case}: {data}"
        );
        assert!(!dir.join("broken").exists());
    }
}
#[test]
fn long_plan_repeats_issued_identity_on_all_pages_and_rejects_unidentified_records() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let mut p = input();
    let base = p["drawings"][0]["dimensions"][0].clone();
    p["drawings"][0]["dimensions"] = json!(
        (0..6)
            .map(|i| {
                let mut v = base.clone();
                v["inspection"]["id"] = json!(format!("W{i}"));
                v
            })
            .collect::<Vec<_>>()
    );
    write_source(dir, &p);
    let (ok, res) = cli(dir, &["inspection-form", "p.json", "detail", "issued"]);
    assert!(ok, "{res}");
    let source = fs::read(dir.join("p.json")).unwrap();
    assert_eq!(fs::read(dir.join("issued/design.json")).unwrap(), source);
    let print = fs::read(dir.join("issued/inspection.pdf")).unwrap();
    let pdf = String::from_utf8_lossy(&print);
    assert!(pdf.contains("/Count 2") && pdf.contains("Page 1 / 2") && pdf.contains("Page 2 / 2"));
    let rev = res["result"]["plan"]["source_revision"].as_str().unwrap();
    assert_eq!(pdf.matches(rev).count(), 2);
    let report = || {
        cli(
            dir,
            &["inspection-report", "p.json", "detail", "actual.csv"],
        )
    };
    records(dir, |r| {
        r.remove(1);
    });
    assert!(
        report().1["error"]
            .as_str()
            .unwrap()
            .contains("missing its form identity")
    );
    records(dir, |r| {
        let col = r[0].iter().position(|c| c == "reading").unwrap();
        set(&mut r[2], col, "NaN");
    });
    assert!(
        report().1["error"]
            .as_str()
            .unwrap()
            .contains("Reading must be finite")
    );
}
