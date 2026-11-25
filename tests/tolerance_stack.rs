use cadex::project::{Model, Project};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn design() -> Value {
    serde_json::from_str(include_str!("../examples/axial_endplay.json")).unwrap()
}
fn evaluate(v: &Value) -> anyhow::Result<Value> {
    let p: Project = serde_json::from_value(v.clone())?;
    Model::build(&p)?.check_report(&p, "axial_endplay")
}
fn near(v: &Value, expected: f64) {
    let n = v.as_f64().unwrap();
    assert!((n - expected).abs() < 1e-10, "{n} != {expected}");
}
fn check(v: &mut Value) -> &mut Value {
    &mut v["checks"][0]
}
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

#[test]
fn measured_endplay_has_four_physical_sources_and_independent_hand_bounds() {
    let v = design();
    let r = evaluate(&v).unwrap();
    assert_eq!(r["status"], "passed");
    assert_eq!(r["axis_world"], json!([1., 0., 0.]));
    assert_eq!(r["units"], "mm");
    near(&r["nominal_mm"], 30.30 - 28. - 1. - 1.);
    near(&r["minimum_mm"], 30.26 - 28.02 - 1.015 - 1.015);
    near(&r["maximum_mm"], 30.36 - 27.98 - 0.99 - 0.99);
    assert_eq!(r["violations"], json!([]));
    let mut at_limits = v.clone();
    check(&mut at_limits)["minimum"] = json!(0.21);
    check(&mut at_limits)["maximum"] = json!(0.40);
    assert_eq!(evaluate(&at_limits).unwrap()["status"], "passed");
    let records = r["sources"].as_array().unwrap();
    assert_eq!(records.len(), 4);
    let roller = &records[1];
    assert_eq!(roller["evidence"]["kind"], "plane_spacing");
    assert_eq!(roller["evidence"]["part"], "roller");
    assert_eq!(roller["evidence"]["occurrence"], "wheel");
    let faces = roller["evidence"]["faces"].as_array().unwrap();
    let [a, b] = [&faces[0], &faces[1]];
    near(&a["surface_point_world_mm"][0], 5.15);
    near(&b["surface_point_world_mm"][0], 33.15);
    assert_ne!(a["face_index"], b["face_index"]);
    assert_eq!(
        records[2]["evidence"]["part"],
        records[3]["evidence"]["part"]
    );
    assert_ne!(
        records[2]["evidence"]["occurrence"],
        records[3]["evidence"]["occurrence"]
    );
    near(&records[2]["contribution"]["minimum_mm"], -1.015);
    near(&records[2]["contribution"]["maximum_mm"], -0.99);
}

#[test]
fn signed_reuse_cancels_shared_sources_while_distinct_parts_vary_separately() {
    let mut v = design();
    let c = check(&mut v);
    c["sources"] = json!([c["sources"][2].clone(), c["sources"][3].clone()]);
    c["terms"] = json!([{"source":"washer_L","coefficient":2},
        {"source":"washer_L","coefficient":-1},{"source":"washer_R","coefficient":-1}]);
    c["minimum"] = json!(-0.025);
    c["maximum"] = json!(0.025);
    let r = evaluate(&v).unwrap();
    assert_eq!(r["status"], "passed", "{r}");
    near(&r["nominal_mm"], 0.);
    near(&r["minimum_mm"], -0.025);
    near(&r["maximum_mm"], 0.025);
    assert_eq!(r["sources"][0]["coefficients"], json!([2, -1]));
    assert_eq!(r["sources"][0]["net_coefficient"], 1);
    let c = check(&mut v);
    c["sources"].as_array_mut().unwrap().pop();
    c["terms"] =
        json!([{"source":"washer_L","coefficient":1},{"source":"washer_L","coefficient":-1}]);
    c["minimum"] = json!(0);
    c["maximum"] = json!(0);
    let r = evaluate(&v).unwrap();
    assert_eq!(r["status"], "passed");
    assert_eq!(r["sources"][0]["net_coefficient"], 0);
    near(&r["minimum_mm"], 0.);
    near(&r["maximum_mm"], 0.);
}

fn catalog() -> Value {
    let mut v = design();
    let c = check(&mut v);
    c["sources"] = json!([{"id":"span","nominal_mm":0.3,"tolerance_mm":0},
        {"id":"a","nominal_mm":0.1,"deviations_mm":[0,0]},
        {"id":"b","nominal_mm":0.2,"tolerance_mm":0}]);
    c["terms"] = json!([{"source":"span","coefficient":1},{"source":"a","coefficient":-1},{"source":"b","coefficient":-1}]);
    c["minimum"] = json!(0);
    c["maximum"] = json!(0);
    v
}
#[test]
fn decimal_limit_equality_and_unilateral_offsets_are_evaluated_without_hidden_margin() {
    let mut v = catalog();
    let r = evaluate(&v).unwrap();
    assert_eq!(r["status"], "passed");
    assert_eq!(r["minimum_mm"], 0.);
    // A catalog tolerance can place an entire manufacturing zone above nominal.
    check(&mut v)["sources"][1]["deviations_mm"] = json!([0.0000001, 0.0000002]);
    let r = evaluate(&v).unwrap();
    assert_eq!(r["status"], "failed");
    let failure = &r["violations"][0];
    assert_eq!(failure["bound"], "minimum");
    assert_eq!(failure["nominal_outside"], false);
    near(&failure["shortfall_mm"], 0.0000002);
    assert_eq!(failure["adverse_contributors"][0]["source"], "a");
    near(
        &failure["adverse_contributors"][0]["source_deviation_mm"],
        0.0000002,
    );
    near(
        &failure["adverse_contributors"][0]["functional_shift_mm"],
        -0.0000002,
    );
}
#[test]
fn common_setup_offset_on_different_nominals_can_cancel_intentionally() {
    let mut v = catalog();
    let c = check(&mut v);
    c["sources"] = json!([
        {"id":"first_nominal","nominal_mm":15,"tolerance_mm":0},
        {"id":"second_nominal","nominal_mm":12.5,"tolerance_mm":0},
        {"id":"same_stop","offset_mm":0,"deviations_mm":[-0.01,0.02]}]);
    c["terms"] = json!([
        {"source":"first_nominal","coefficient":1}, {"source":"same_stop","coefficient":1},
        {"source":"second_nominal","coefficient":-1},{"source":"same_stop","coefficient":-1}]);
    c["minimum"] = json!(2.5);
    c["maximum"] = json!(2.5);
    let report = evaluate(&v).unwrap();
    assert_eq!(report["status"], "passed");
    near(&report["minimum_mm"], 2.5);
    near(&report["maximum_mm"], 2.5);
    assert_eq!(report["sources"][2]["evidence"]["kind"], "authored_offset");
    assert_eq!(report["sources"][2]["net_coefficient"], 0);
    let terms = check(&mut v)["terms"].as_array_mut().unwrap();
    for coefficient in [
        9_007_199_254_740_991_i64,
        9_007_199_254_740_991,
        -9_007_199_254_740_991,
        -9_007_199_254_740_991,
    ] {
        terms.push(json!({"source":"same_stop","coefficient":coefficient}));
    }
    assert_eq!(evaluate(&v).unwrap()["status"], "passed");
}
#[test]
fn malformed_sources_and_ambiguous_placed_geometry_fail_with_named_diagnostics() {
    let base = design();
    let mut inputs = vec![];
    let cases = [
        ("/checks/0/axis", json!([0, 0, 0]), "nonzero"),
        ("/checks/0/axis", json!([0, 0, 1]), "parallel"),
        (
            "/checks/0/sources/0/deviations_mm",
            json!([0.1, -0.1]),
            "exceeds upper",
        ),
        (
            "/checks/0/sources/0/occurrence",
            json!("no_bearing"),
            "Unknown leaf",
        ),
        (
            "/checks/0/sources/0/face_points/0",
            json!([4, 12, 14]),
            "No trimmed face",
        ),
        (
            "/checks/0/sources/0/face_points/0",
            json!([4, 0, 10]),
            "Ambiguous",
        ),
        (
            "/checks/0/sources/0/face_points/0",
            json!([2, 15.075, 14]),
            "planar face",
        ),
        (
            "/checks/0/sources/1/tolerance_mm",
            json!(-0.01),
            "nonnegative",
        ),
        ("/checks/0/terms/0/coefficient", json!(0.25), "integer"),
        (
            "/checks/0/terms/0/coefficient",
            json!(9_007_199_254_740_992_i64),
            "integer",
        ),
        (
            "/checks/0/terms/0/source",
            json!("phantom"),
            "Unknown stack source",
        ),
        ("/checks/0/maximum", json!(0.1), "minimum exceeds maximum"),
    ];
    for (pointer, value, error) in cases {
        let mut v = base.clone();
        *v.pointer_mut(pointer).unwrap() = value;
        inputs.push((v, error));
    }
    let mut v = base.clone();
    check(&mut v)["sources"][3]["occurrence"] = json!("washer_L");
    inputs.push((v, "Reuse its source ID"));
    let mut v = base.clone();
    check(&mut v)["sources"][1]
        .as_object_mut()
        .unwrap()
        .remove("tolerance_mm");
    inputs.push((v, "Specify exactly one"));
    let mut v = base.clone();
    check(&mut v)["sources"][0]["nominal_mm"] = json!(30.3);
    inputs.push((v, "Specify exactly one"));
    let mut v = base.clone();
    check(&mut v)["sources"][0]["speling"] = json!(1);
    inputs.push((v, "unknown field"));
    let mut v = catalog();
    check(&mut v)["sources"][1]["deviations_mm"] = json!([-0.2, 0]);
    inputs.push((v, "negative manufactured"));
    for (input, error) in inputs {
        let e = evaluate(&input).unwrap_err();
        assert!(
            format!("{e:#}").contains(error),
            "Expected {error}, got {e:#}"
        );
    }
}

#[test]
fn nested_rotated_occurrence_reports_both_failed_limits_and_world_witnesses() {
    let mut v = design();
    v["assemblies"].as_array_mut().unwrap().push(json!({
        "id":"instrument","instances":[{"id":"station","ref":"idler",
            "rotation":{"axis":[0,0,1],"degrees":90},"translation":[100,200,30]}]}));
    let c = check(&mut v);
    c["ref"] = json!("instrument");
    c["axis"] = json!([0, -2, 0]);
    c["minimum"] = json!(0.24);
    c["maximum"] = json!(0.38);
    for s in c["sources"].as_array_mut().unwrap() {
        s["occurrence"] = json!(format!("station/{}", s["occurrence"].as_str().unwrap()));
    }
    let r = evaluate(&v).unwrap();
    assert_eq!(r["status"], "failed");
    let violations = r["violations"].as_array().unwrap();
    assert_eq!(violations.len(), 2);
    assert_eq!(violations[0]["bound"], "minimum");
    near(&violations[0]["shortfall_mm"], 0.03);
    assert_eq!(violations[1]["bound"], "maximum");
    near(&violations[1]["shortfall_mm"], 0.02);
    let upper = &violations[1]["adverse_contributors"];
    assert_eq!(upper[1]["source"], "roller_width");
    near(&upper[1]["source_deviation_mm"], -0.02);
    near(&upper[1]["functional_shift_mm"], 0.02);
    let pt = &r["sources"][0]["evidence"]["faces"][0]["surface_point_world_mm"];
    for (i, expected) in [95., 204., 40.].into_iter().enumerate() {
        near(&pt[i], expected);
    }
}

#[test]
fn release_paths_preserve_guarded_source_and_return_adverse_corner_on_failure() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let path = dir.join("idler.json");
    let v = design();
    let bytes = serde_json::to_vec_pretty(&v).unwrap();
    fs::write(&path, &bytes).unwrap();
    let (ok, good) = cli(dir, &["validate", "idler.json"]);
    assert!(ok, "{good}");
    let (ok, good) = cli(dir, &["package", "idler.json", "issued"]);
    assert!(ok, "{good}");
    let manifest: Value =
        serde_json::from_slice(&fs::read(dir.join("issued/manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["validation"]["checks"][0]["status"], "passed");
    let baseline = manifest["source_revision"].as_str().unwrap();
    let commands = json!([{"op":"parameter.set","part":"roller","name":"length","value":28.05}]);
    fs::write(dir.join("rev.json"), serde_json::to_vec(&commands).unwrap()).unwrap();
    for tail in [vec!["--preview"], vec!["--revision", baseline]] {
        let mut args = vec!["apply", "idler.json", "rev.json"];
        args.extend(tail);
        let (ok, fail) = cli(dir, &args);
        assert!(!ok, "{fail}");
        assert_eq!(fail["check"]["id"], "axial_endplay", "{fail}");
        near(&fail["check"]["minimum_mm"], 0.16);
        near(&fail["check"]["violations"][0]["shortfall_mm"], 0.04);
        assert_eq!(
            fail["check"]["violations"][0]["adverse_contributors"]
                .as_array()
                .unwrap()
                .len(),
            4
        );
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
    let mut failed = v;
    failed["parts"][1]["parameters"]["length"] = json!(28.05);
    fs::write(
        dir.join("failed.json"),
        serde_json::to_vec(&failed).unwrap(),
    )
    .unwrap();
    let (ok, reply) = cli(dir, &["check-report", "failed.json", "axial_endplay"]);
    assert!(ok, "{reply}");
    assert_eq!(reply["result"]["status"], "failed");
    let (ok, fail) = cli(dir, &["package", "failed.json", "rejected"]);
    assert!(!ok, "{fail}");
    assert_eq!(fail["check"]["id"], "axial_endplay");
    assert!(!dir.join("rejected").exists());
}
