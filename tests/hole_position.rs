use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, path::Path, process::Command};

const STOCK: &str = include_str!("../examples/drill-block.json");
const BATCH: &str = include_str!("../examples/drill-position.json");
const OBS: &str = include_str!("../examples/drill-position-simulated.csv");

fn cli(dir: &Path, args: &[&str]) -> (bool, Value) {
    let out = Command::new(env!("CARGO_BIN_EXE_cadex"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    (
        out.status.success(),
        serde_json::from_slice(&out.stdout).unwrap(),
    )
}
fn setup(dir: &Path) {
    fs::write(dir.join("project.json"), STOCK).unwrap();
    fs::write(dir.join("batch.json"), BATCH).unwrap();
    assert!(cli(dir, &["apply", "project.json", "batch.json"]).0);
    fs::write(dir.join("observed.csv"), OBS).unwrap();
}
fn position(dir: &Path, extra: &[&str]) -> (bool, Value) {
    let mut cmd = vec!["hole-position", "project.json", "installed_setup"];
    cmd.extend_from_slice(extra);
    cli(dir, &cmd)
}
fn report(dir: &Path) -> (bool, Value) {
    position(dir, &["--readings", "actual.csv"])
}
fn records(dir: &Path, source: &str, edit: impl FnOnce(&[String], &mut Vec<Vec<String>>)) {
    let mut r = csv::Reader::from_path(dir.join(source)).unwrap();
    let h = r
        .headers()
        .unwrap()
        .iter()
        .map(String::from)
        .collect::<Vec<_>>();
    let mut rows = r
        .records()
        .map(|r| r.unwrap().iter().map(String::from).collect())
        .collect();
    edit(&h, &mut rows);
    let mut w = csv::Writer::from_path(dir.join("actual.csv")).unwrap();
    w.write_record(&h).unwrap();
    for row in rows {
        w.write_record(row).unwrap()
    }
    w.flush().unwrap()
}
fn col(header: &[String], name: &str) -> usize {
    header.iter().position(|x| x == name).unwrap()
}
fn near(n: &Value, x: f64) {
    assert!(
        (n.as_f64().unwrap() - x).abs() < 1e-10,
        "{n} disagrees with {x}"
    )
}

#[test]
fn tilted_native_targets_and_separately_registered_observations() {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path();
    setup(dir);
    let (ok, plan) = position(dir, &[]);
    assert!(ok, "{plan}");
    let first = &plan["result"]["targets"][0];
    assert_eq!(first["nominal_xy_mm"], json!([30., 12.]));
    near(
        &first["native_center_world_mm"][0],
        120. + 60. * 30f64.to_radians().cos() + 16. * 0.5,
    );
    near(&first["native_axis_world"][0], -0.5);
    let (ok, result) = position(
        dir,
        &["--readings", "observed.csv", "--plot", "charts/shift.svg"],
    );
    assert!(ok, "{result}");
    let r = &result["result"];
    assert_eq!(r["in_tolerance"], 4);
    assert_eq!(
        r["record_sha256"],
        format!("{:x}", Sha256::digest(OBS.as_bytes()))
    );
    for (i, (dx, dy, z, region)) in [
        (0.06, 0.08, 1.5, "on_limit"),
        (-0.02, 0.03, -0.75, "inside"),
        (0.06, 0., 2., "inside"),
        (0., -0.1, -1., "on_limit"),
    ]
    .into_iter()
    .enumerate()
    {
        let h = &r["holes"][i];
        near(&h["offset_xy_mm"][0], dx);
        near(&h["offset_xy_mm"][1], dy);
        near(&h["diametrical_position_mm"], 2. * dx.hypot(dy));
        near(&h["datum_height_mm"], z);
        assert_eq!(h["limit_relation"], region);
    }
    let original = fs::read(dir.join("charts/shift.svg")).unwrap();
    assert!(
        !position(
            dir,
            &["--readings", "observed.csv", "--plot", "charts/shift.svg"]
        )
        .0
    );
    assert_eq!(fs::read(dir.join("charts/shift.svg")).unwrap(), original);
    records(dir, "observed.csv", |h, rows| {
        // Add one fifth of the measured normal to X. Its in-plane projection
        // must still define the original positive direction.
        let row = rows
            .iter_mut()
            .find(|r| r[0] == "datum_x_direction")
            .unwrap();
        for (key, value) in [("x", "0.6"), ("y", "5.8"), ("z", "4")] {
            row[col(h, key)] = value.into();
        }
    });
    let (ok, skew) = report(dir);
    assert!(ok, "{skew}");
    assert_eq!(skew["result"]["holes"], r["holes"]);
    records(dir, "observed.csv", |h, rows| {
        let h1 = rows.iter_mut().find(|r| r[col(h, "hole")] == "H1").unwrap();
        h1[col(h, "x")] = "334.584799999999999999999".into();
    });
    let (ok, beyond) = report(dir);
    assert!(!ok, "{beyond}");
    assert_eq!(beyond["result"]["holes"][0]["limit_relation"], "outside");
    records(dir, "observed.csv", |h, rows| {
        let hole = col(h, "hole");
        let x = col(h, "x");
        for row in rows {
            match row[hole].as_str() {
                "H3" => row[x..=x + 2].clone_from_slice(&[
                    "310.1696".into(),
                    "-96.2272".into(),
                    "59.154".into(),
                ]),
                "H4" => row[x + 1].clear(),
                _ => (),
            }
        }
    });
    let (ok, result) = report(dir);
    assert!(!ok, "{result}");
    let r = &result["result"];
    assert_eq!(r["missing"], 1);
    assert_eq!(r["out_of_tolerance"], 1);
    near(&r["holes"][2]["diametrical_position_mm"], 0.30);
    near(&r["holes"][2]["margin_mm"], -0.10);
    assert!(r["holes"][3]["offset_xy_mm"].is_null());
    assert_eq!(r["holes"][3]["observed_input_mm"][1], "");
}

#[test]
fn direct_readings_keep_exact_boundary_and_missing_evidence() {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path();
    setup(dir);
    assert!(position(dir, &["--template", "issued.csv"]).0);
    assert!(!position(dir, &["--template", "issued.csv"]).0);
    records(dir, "issued.csv", |h, rows| {
        let hole = col(h, "hole");
        let x = col(h, "x");
        let y = col(h, "y");
        rows.retain(|row| row[hole] != "H4");
        for row in rows {
            match row[hole].as_str() {
                "H1" => {
                    row[x] = "30.06".into();
                    row[y] = "12.08".into()
                }
                "H2" => {
                    row[x] = "8.10000000000000000001".into();
                    row[y] = "16".into()
                }
                _ => (),
            }
        }
    });
    let (ok, result) = report(dir);
    assert!(!ok, "{result}");
    let r = &result["result"];
    assert_eq!(r["missing"], 2);
    assert_eq!(r["holes"][0]["limit_relation"], "on_limit");
    assert_eq!(r["holes"][1]["limit_relation"], "outside");
    assert!(r["holes"][0]["datum_height_mm"].is_null());
    assert!(r["holes"][3]["observed_input_mm"].is_null());
}
#[test]
fn reject_changed_identities_datum_or_duplicate_and_unknown_cells() {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path();
    setup(dir);
    for (kind, field, val, error) in [
        ("form", "source_revision", "00", "Stale source revision"),
        ("hole", "occurrence", "other", "installed occurrence"),
        ("setup_origin", "y", "0", "Altered nominal setup frame"),
        ("hole", "nominal_y_mm", "99", "Changed nominal"),
        ("hole", "diametrical_limit_mm", "12", "Changed nominal"),
        ("hole", "hole", "H9", "Unknown or unselected hole"),
        ("hole", "coordinates", "setup_xy", "Mixed coordinate"),
        ("datum_origin", "record", "invalid", "Unknown hole-position"),
        ("datum_normal", "z", "", "Incomplete or invalid"),
        ("hole", "x", "NaN", "Invalid observation"),
    ] {
        records(dir, "observed.csv", |h, rows| {
            let row = rows.iter_mut().find(|r| r[0] == kind).unwrap();
            row[col(h, field)] = val.into()
        });
        let (ok, r) = report(dir);
        assert!(
            !ok && r["error"].as_str().unwrap().contains(error),
            "{kind}/{field}: {r}"
        );
    }
    for (kind, msg) in [
        ("hole", "Duplicate hole reading"),
        ("form", "Duplicate frame or datum"),
    ] {
        records(dir, "observed.csv", |_, rows| {
            rows.push(rows.iter().find(|r| r[0] == kind).unwrap().clone())
        });
        assert!(report(dir).1["error"].as_str().unwrap().contains(msg))
    }
    records(dir, "observed.csv", |h, rows| {
        let r = rows.iter_mut().find(|r| r[0] == "datum_normal").unwrap();
        for (k, v) in [("x", "3"), ("y", "4"), ("z", "0")] {
            r[col(h, k)] = v.into()
        }
    });
    assert!(
        report(dir).1["error"]
            .as_str()
            .unwrap()
            .contains("parallel")
    );
    records(dir, "observed.csv", |_, r| {
        r.retain(|r| r[0] != "datum_origin")
    });
    assert!(report(dir).1["error"].as_str().unwrap().contains("datum"));
    let mut p: Value =
        serde_json::from_slice(&fs::read(dir.join("project.json")).unwrap()).unwrap();
    p["parameters"]["installation_tilt"] = json!(45);
    fs::write(
        dir.join("project.json"),
        serde_json::to_vec_pretty(&p).unwrap(),
    )
    .unwrap();
    let (ok, plan) = position(dir, &[]);
    assert!(ok);
    let first = &plan["result"]["targets"][0];
    assert_eq!(first["nominal_xy_mm"], json!([30., 12.]));
    near(&first["native_axis_world"][0], -0.5_f64.sqrt());
    assert!(
        position(dir, &["--readings", "observed.csv"]).1["error"]
            .as_str()
            .unwrap()
            .contains("Stale")
    );
}
#[test]
fn only_recognized_explicit_holes_and_positive_limits_can_be_issued() {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path();
    setup(dir);
    let mut p: Value =
        serde_json::from_slice(&fs::read(dir.join("project.json")).unwrap()).unwrap();
    let pattern = |limit: f64, holes: Value| json!({"diametrical_limit_mm":limit,"holes":holes});
    let i = p["hole_setups"]
        .as_array()
        .unwrap()
        .iter()
        .position(|s| s["id"] == "installed_setup")
        .unwrap();
    for (k, reason) in [
        (pattern(0., json!(["H1"])), "positive"),
        (pattern(0.2, json!([])), "at least one"),
        (pattern(0.2, json!(["H1", "H1"])), "Duplicate hole"),
        (pattern(0.2, json!(["H0"])), "Unknown hole"),
    ] {
        p["hole_setups"][i]["position_inspection"] = k;
        fs::write(dir.join("project.json"), serde_json::to_vec(&p).unwrap()).unwrap();
        let (ok, r) = position(dir, &[]);
        assert!(!ok && r["error"].as_str().unwrap().contains(reason), "{r}");
    }
}
