use cadex::{
    hole_map,
    project::{Model, Project},
    threads,
};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn fixture() -> Project {
    serde_json::from_str(include_str!("../examples/vacuum-fixture.json")).unwrap()
}
fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} != {b}");
}
fn num(v: &Value, k: &str) -> f64 {
    v[k].as_f64().unwrap()
}
fn read(model: &Model, p: &Project, i: usize) -> Value {
    model
        .check_report(p, p.checks[i]["id"].as_str().unwrap())
        .unwrap()
}
#[test]
fn actual_thread_wall_and_both_hands_are_located_on_nominal_geometry() {
    let p = fixture();
    let m = Model::build(&p).unwrap();
    let t = threads::inspect(&m, "vacuum_fixture", None).unwrap();
    assert_eq!(t["threads"].as_array().unwrap().len(), 4);
    let female = &threads::inspect(&m, "fixture_base", None).unwrap()["threads"][0];
    near(num(female, "modeled_diameter_mm"), 6.8);
    near(num(female, "wall_end_mm"), 18.);
    near(
        num(female, "drilled_depth_mm"),
        18. + 3.4 / 59_f64.to_radians().tan(),
    );
    assert_eq!(female["termination"], "blind_point");
    near(num(female, "full_thread_length_mm"), 12.);
    let male = &threads::inspect(&m, "vacuum_fixture", Some("screw_lh")).unwrap()["threads"][0];
    assert_eq!(male["designation"], "M8 x 1.25 - 6g LH");
    assert_eq!(male["origin_mm"], json!([80., 12., 13.]));
    near(num(male, "wall_start_mm"), 0.5);
    near(num(male, "wall_end_mm"), 19.);
    for i in 0..2 {
        let r = read(&m, &p, i);
        assert_eq!(r["status"], "passed", "{r}");
        near(num(&r, "projected_engagement_mm"), 9.5);
        near(num(&r, "blind_or_reduction_clearance_mm"), 7.);
        near(
            num(&r, "axial_floor_to_tip_mm"),
            7. + 3.4 / 59_f64.to_radians().tan(),
        );
    }
    let h = hole_map::measure(&m, &p.hole_setups[0]).unwrap();
    assert_eq!(h.holes.iter().map(|h| h.threads.len()).sum::<usize>(), 2);
    assert_eq!(h.holes.len(), 2);
    assert!(
        h.other_openings
            .iter()
            .any(|x| x.classification == "annular_recess")
    );
}
#[test]
fn mixed_sheet_keeps_ordinary_viewer_dimensions_and_purchasing_boundaries() {
    let mut p = fixture();
    p.parts[2]["purchase"] = json!({"manufacturer":"Fixture test supplier","part_number":"RH-A","description":"Slotted right-hand screw"});
    p.drawings[0]["dimensions"] =
        json!([{"view":"top","axis":"x","from":[0,0],"to":[100,0],"at":3}]);
    let m = Model::build(&p).unwrap();
    let rows = m.bom("vacuum_fixture").unwrap();
    let rows = rows.as_array().unwrap();
    assert_eq!(
        rows.iter().find(|r| r["ref"] == "clamp_screw_rh").unwrap()["purchase"]["part_number"],
        "RH-A"
    );
    assert!(
        rows.iter()
            .find(|r| r["ref"] == "clamp_screw_lh")
            .unwrap()
            .get("purchase")
            .is_none()
    );
    let dims = cadex::viewer_dimensions::report(&p, &m, "fixture_base").unwrap();
    assert!(
        dims.dimension_warnings.is_empty(),
        "{}",
        serde_json::to_string(&dims.dimension_warnings).unwrap()
    );
    assert!(
        dims.dimensions
            .iter()
            .any(|d| (d.value - 100.).abs() < 1e-7)
    );
}
#[test]
fn tilted_nested_occurrences_preserve_lengths_and_move_thread_evidence() {
    let mut p = fixture();
    p.assemblies.push(
        json!({"id":"machine","instances":[{"id":"mounted","ref":"vacuum_fixture",
        "translation":[70,-10,35],"rotation":{"axis":[1,2,3],"degrees":43}}]}),
    );
    p.checks[1]["ref"] = json!("machine");
    p.checks[1]["internal"]["occurrence"] = json!("mounted/base");
    p.checks[1]["external"]["occurrence"] = json!("mounted/screw_lh");
    let m = Model::build(&p).unwrap();
    let r = read(&m, &p, 1);
    assert_eq!(r["status"], "passed");
    near(num(&r, "projected_engagement_mm"), 9.5);
    near(num(&r, "axis_angle_deg"), 0.);
    let a = &threads::inspect(&m, "machine", Some("mounted/screw_lh")).unwrap()["threads"][0];
    assert_ne!(a["axis"], json!([0., 0., 1.]));
    assert!(threads::inspect(&m, "machine", Some("screw_lh")).is_err());
}
#[test]
fn interface_uses_exact_native_axes_after_a_toleranced_surface_selection() {
    let mut p = fixture();
    let tap = &mut p.parts[0]["threads"][0];
    tap["origin"] = json!([20.000003, 12, 24]);
    tap["axis"] = json!([0.00000002, 0, -1]);
    let model = Model::build(&p).unwrap();
    let report = read(&model, &p, 0);
    assert_eq!(num(&report, "axis_offset_mm"), 0.);
    assert_eq!(num(&report, "axis_angle_deg"), 0.);
    let data = threads::inspect(&model, "fixture_base", None).unwrap();
    assert_eq!(data["threads"][0]["origin_mm"], json!([20., 12., 24.]));
    assert_eq!(data["threads"][0]["axis"], json!([0., 0., -1.]));
}
#[test]
fn mating_failures_preserve_the_signed_evidence_for_the_failed_criteria() {
    let wrong = |p: Project, criterion: &str| {
        let m = Model::build(&p).unwrap();
        let r = read(&m, &p, 0);
        assert_eq!(r["status"], "failed", "{r}");
        assert!(
            r["failed_criteria"]
                .as_array()
                .unwrap()
                .contains(&json!(criterion)),
            "{r}"
        );
        assert!(m.checks(&p).is_err());
        r
    };
    for (k, v, criterion) in [
        ("pitch", json!(1), "pitch"),
        ("hand", json!("left"), "hand"),
        ("nominal_diameter", json!(8.1), "nominal_diameter"),
    ] {
        let mut p = fixture();
        p.parts[0]["threads"][0][k] = v;
        wrong(p, criterion);
    }
    let mut p = fixture();
    p.assemblies[0]["instances"][2]["translation"][0] = json!(20.2);
    near(num(&wrong(p, "axis_offset"), "axis_offset_mm"), 0.2);
    let mut p = fixture();
    p.assemblies[0]["instances"][2]["rotation"] = json!({"axis":[1,0,0],"degrees":2});
    near(num(&wrong(p, "axis_angle"), "axis_angle_deg"), 2.);
    let mut p = fixture();
    p.parameters.insert("grip_length".into(), json!(27));
    near(
        num(
            &wrong(p, "bottom_clearance"),
            "blind_or_reduction_clearance_mm",
        ),
        -1.,
    );
    let mut p = fixture();
    p.parameters.insert("shoe_thickness".into(), json!(13));
    near(num(&wrong(p, "engagement"), "projected_engagement_mm"), 4.5);
}
#[test]
fn invalid_declarations_are_rejected_even_without_an_assembly_check() {
    for (part, i, key, bad) in [
        (0, 0, "surface_point", json!([20, 12, 15])),
        (0, 0, "modeled_diameter", json!(7.0)),
        (0, 0, "origin", json!([20, 12, 23])),
        (0, 0, "axis", json!([1, 0, 0])),
        (0, 0, "full_thread_length", json!(19)),
        (2, 0, "full_thread_start", json!(0)),
        (2, 0, "class", json!("6H")),
    ] {
        let mut p = fixture();
        p.checks.clear();
        p.parts[part]["threads"][i][key] = bad;
        assert!(Model::build(&p).is_err(), "accepted {key}");
    }
    let mut p = fixture();
    p.parts[0]["features"].as_array_mut().unwrap().push(
        json!({"id":"side_cut","op":"holes","centers":[[0,12,12]],"axis":[1,0,0],"diameter":2}),
    );
    assert!(Model::build(&p).is_err());
    let mut p = fixture();
    let mut duplicate = p.parts[0]["threads"][0].clone();
    duplicate["id"] = json!("conflicting");
    p.parts[0]["threads"]
        .as_array_mut()
        .unwrap()
        .push(duplicate);
    assert!(Model::build(&p).is_err());
}
#[test]
fn a_concentric_gasket_groove_does_not_replace_the_direct_tapped_opening() {
    let mut p = fixture();
    p.parts[0]["features"].as_array_mut().unwrap().push(json!({
        "id":"annular_control","op":"extrude","mode":"cut","origin":[20,12,22],"length":3,
        "profile":{"outer":{"diameter":21},"holes":[{"diameter":18}]}
    }));
    let m = Model::build(&p).unwrap();
    let female = &threads::inspect(&m, "fixture_base", None).unwrap()["threads"][0];
    near(num(female, "modeled_diameter_mm"), 6.8);
    near(num(female, "wall_end_mm"), 18.);
    assert_eq!(read(&m, &p, 0)["status"], "passed");
}
#[test]
fn a_second_metric_size_updates_its_physical_pilot_studs_and_callouts() {
    let mut p = fixture();
    for (key, value) in [("major", 6.), ("pitch", 1.), ("pilot", 5.)] {
        p.parameters.insert(key.into(), json!(value));
    }
    let m = Model::build(&p).unwrap();
    let chart = hole_map::measure(&m, &p.hole_setups[0]).unwrap();
    assert_eq!(chart.holes[1].threads[0].designation, "M6 x 1 - 6H LH");
    near(chart.holes[1].entry_diameter_mm, 5.);
    let stud = &threads::inspect(&m, "clamp_screw_rh", None).unwrap()["threads"][0];
    near(num(stud, "modeled_diameter_mm"), 6.);
    assert_eq!(read(&m, &p, 1)["status"], "passed");
}
#[test]
fn through_bores_and_chamfered_entries_keep_their_true_axial_limits() {
    let mut p = fixture();
    let ops = p.parts[0]["features"].as_array_mut().unwrap();
    ops.retain(|v| !v["id"].as_str().unwrap().starts_with("point_"));
    let pilot = ops.iter_mut().find(|v| v["id"] == "tap_drills").unwrap();
    pilot.as_object_mut().unwrap().remove("depth");
    pilot["countersink"] = json!({"diameter":8.6,"angle":90});
    let m = Model::build(&p).unwrap();
    let r = read(&m, &p, 0);
    assert_eq!(r["status"], "passed");
    assert!(r["blind_or_reduction_clearance_mm"].is_null());
    let female = &threads::inspect(&m, "fixture_base", None).unwrap()["threads"][0];
    near(num(female, "wall_start_mm"), 0.9);
    near(num(female, "drilled_depth_mm"), 24.);
    p.parts[0]["threads"][0]["full_thread_start"] = json!(0.5);
    assert!(Model::build(&p).is_err());
}

fn cli(d: &Path, args: &[&str], ok: bool) -> Value {
    let cmd = Command::new(env!("CARGO_BIN_EXE_cadex"))
        .current_dir(d)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&cmd.stdout).unwrap();
    assert_eq!(cmd.status.success(), ok, "{args:?}: {v}");
    v
}
fn save(d: &Path, name: &str, v: &Value) {
    fs::write(d.join(name), serde_json::to_vec(v).unwrap()).unwrap();
}
#[test]
fn public_edits_and_package_reject_changed_engagement_and_forged_thread_instructions() {
    use sha2::{Digest, Sha256};
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    fs::write(
        d.join("fixture.json"),
        include_bytes!("../examples/vacuum-fixture.json"),
    )
    .unwrap();
    let t = cli(
        d,
        &[
            "threads",
            "fixture.json",
            "vacuum_fixture",
            "--occurrence",
            "screw_lh",
        ],
        true,
    );
    assert_eq!(t["result"]["threads"][0]["hand"], "left");
    cli(d, &["validate", "fixture.json"], true);
    save(
        d,
        "valid.json",
        &json!([{"op":"parameter.set","name":"shoe_thickness","value":10}]),
    );
    cli(d, &["apply", "fixture.json", "valid.json"], true);
    let original = fs::read(d.join("fixture.json")).unwrap();
    save(
        d,
        "bad.json",
        &json!([{"op":"parameter.set","name":"shoe_thickness","value":15}]),
    );
    let rejection = cli(d, &["apply", "fixture.json", "bad.json"], false);
    assert!(rejection.to_string().contains("engagement"));
    assert_eq!(fs::read(d.join("fixture.json")).unwrap(), original);
    cli(d, &["package", "fixture.json", "kit"], true);
    cli(d, &["verify-package", "kit", "--manufacturing"], true);
    let path = "setups/tap_setup.csv";
    let bytes = fs::read(d.join("kit").join(path)).unwrap();
    let mut r = csv::Reader::from_reader(bytes.as_slice());
    let mut out = csv::Writer::from_writer(Vec::new());
    let hdr = r.headers().unwrap().clone();
    out.write_record(&hdr).unwrap();
    let col = hdr.iter().position(|c| c == "hand").unwrap();
    let mut changed = 0;
    for row in r.records() {
        let mut v: Vec<_> = row.unwrap().iter().map(str::to_owned).collect();
        if v[0] == "thread" && v[col] == "left" {
            v[col] = "right".into();
            changed += 1;
        }
        out.write_record(v).unwrap();
    }
    assert_eq!(changed, 1);
    let bad = out.into_inner().unwrap();
    fs::write(d.join("kit").join(path), &bad).unwrap();
    let mut mf: Value =
        serde_json::from_slice(&fs::read(d.join("kit/manifest.json")).unwrap()).unwrap();
    mf["sha256"][path] = json!(format!("{:x}", Sha256::digest(bad)));
    save(d, "kit/manifest.json", &mf);
    assert!(
        cli(d, &["verify-package", "kit", "--manufacturing"], false)
            .to_string()
            .contains("Thread designation differs")
    );
}
