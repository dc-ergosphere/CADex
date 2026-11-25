use cadex::{
    axes,
    project::{Model, Project},
};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn design() -> Value {
    json!({
        "format":"cadex/1","units":"mm","parameters":{"width":100},
        "parts":[
            {"id":"shaft","parameters":{"journal_length":"width+4"},
                "features":[{"id":"journal","op":"cylinder","diameter":4,"length":"journal_length"}]},
            {"id":"bearing","parameters":{"bearing_width":10},"features":[
                {"id":"outer","op":"cylinder","diameter":10,"length":"bearing_width"},
                {"id":"bore","op":"holes","diameter":5,"centers":[[0,0,0]]}]}],
        "assemblies":[
            {"id":"spindle","instances":[
                {"id":"shaft","ref":"shaft"},
                {"id":"bearing","ref":"bearing","translation":[0,0,{"expr":"width+4"}],
                    "rotation":{"axis":[1,0,0],"degrees":180}}]},
            {"id":"bench","instances":[
                {"id":"left","ref":"spindle","translation":[100,30,5],"rotation":{"axis":[0,1,0],"degrees":90}},
                {"id":"right","ref":"spindle","translation":[0,60,0]}]}],
        "checks":[
            {"id":"bearing_alignment","ref":"bench","metric":"axis_angle_deg","first":"left/shaft","second":"left/bearing",
                "first_point":[2,0,{"expr":"journal_length-5"}],"second_point":[2.5,0,{"expr":"bearing_width/2"}],"maximum":0.01},
            {"id":"journal_offset","ref":"bench","metric":"axis_offset_mm","first":"left/shaft","second":"left/bearing",
                "first_point":[2,0,{"expr":"journal_length-5"}],"second_point":[2.5,0,{"expr":"bearing_width/2"}],"maximum":0.01}],
        "drawings":[]
    })
}

fn build(v: &Value) -> (Project, Model) {
    let p = serde_json::from_value(v.clone()).unwrap();
    let m = Model::build(&p).unwrap();
    (p, m)
}

fn near(v: &Value, expected: f64) {
    assert!(
        (v.as_f64().unwrap() - expected).abs() < 1e-7,
        "{v} != {expected}"
    );
}

#[test]
fn rotated_repeated_installations_and_reversed_axes_follow_local_witness_expressions() {
    let mut doc = design();
    for width in [100, 150] {
        doc["parameters"]["width"] = json!(width);
        let (p, m) = build(&doc);
        assert_eq!(m.checks(&p).unwrap().len(), 2);
        let r = m.check_report(&p, "journal_offset").unwrap();
        let g = &r["geometry"];
        near(&g["axis_angle_deg"], 0.);
        near(&g["axis_offset_mm"], 0.);
        near(&g["first"]["diameter_mm"], 4.);
        near(&g["second"]["diameter_mm"], 5.);
        near(&g["first"]["axis_world"][0], 1.);
        near(&g["second"]["axis_world"][0], -1.);
        near(&g["first"]["station_world_mm"][0], 100. + width as f64 - 1.);
        near(
            &g["second"]["station_world_mm"][0],
            100. + width as f64 - 1.,
        );
        near(&g["first"]["surface_point_world_mm"][2], 3.);
        near(&g["second"]["station_world_mm"][1], 30.);
        let r = axes::inspect(
            &m,
            "bench",
            ("left/shaft", [2., 0., 4.]),
            ("right/bearing", [2.5, 0., 5.]),
            0.001,
        )
        .unwrap();
        near(&r["axis_angle_deg"], 90.);
        assert!(r["axis_offset_mm"].as_f64().unwrap() > 60.);
    }
}

#[test]
fn skew_axes_report_the_transverse_offset_at_both_selected_stations() {
    let mut doc = design();
    doc["assemblies"][0]["instances"][1]["translation"] = json!([0, 3, 2]);
    doc["assemblies"][0]["instances"][1]["rotation"] = json!({"axis":[0,1,0],"degrees":30});
    let (_, m) = build(&doc);
    let first = ("shaft", [2., 0., 2.]);
    let second = ("bearing", [2.5, 0., 4.]);
    let g = axes::inspect(&m, "spindle", first, second, 0.001).unwrap();
    near(&g["axis_angle_deg"], 30.);
    near(&g["first_station_to_second_axis_mm"], 3.);
    near(&g["second_station_to_first_axis_mm"], 13_f64.sqrt());
    near(&g["axis_offset_mm"], 13_f64.sqrt());
    near(&g["second_station_on_first_axis_world_mm"][0], 0.);
    near(&g["second_station_on_first_axis_world_mm"][1], 0.);
    near(
        &g["second_station_on_first_axis_world_mm"][2],
        2. + 2. * 3_f64.sqrt(),
    );
    let reversed = axes::inspect(&m, "spindle", second, first, 0.001).unwrap();
    near(&reversed["axis_angle_deg"], 30.);
    near(&reversed["axis_offset_mm"], 13_f64.sqrt());
    near(&reversed["second_station_to_first_axis_mm"], 3.);
}

#[test]
fn trimmed_face_selection_rejects_misses_ambiguity_and_duplicate_face() {
    let (_, m) = build(&design());
    let axis = |p, tol| {
        axes::inspect(
            &m,
            "bearing",
            ("bearing", p),
            ("bearing", [5., 0., 5.]),
            tol,
        )
    };
    let g = axis([2.5, 0., 5.], 0.001).unwrap();
    near(&g["axis_offset_mm"], 0.);
    assert_ne!(g["first"]["face_index"], g["second"]["face_index"]);
    for (p, tol, why) in [
        (
            [2.5, 0., 50.],
            0.001,
            "misses every trimmed cylindrical face",
        ),
        ([3.75, 0., 5.], 1.3, "Ambiguous cylinder selection"),
        ([5., 0., 5.], 0.001, "two distinct cylindrical faces"),
        ([2.5, 0., 5.], -1., "nonnegative"),
    ] {
        assert!(format!("{:#}", axis(p, tol).unwrap_err()).contains(why));
    }
    let angled = axes::inspect(
        &m,
        "bench",
        ("left/shaft", [2., 0., 0.]),
        ("missing/bearing", [2.5, 0., 5.]),
        0.001,
    );
    assert!(
        format!("{:#}", angled.unwrap_err()).contains("Unknown leaf occurrence missing/bearing")
    );
    let near_hit = axis([2.5004, 0., 5.], 0.0005).unwrap();
    near(&near_hit["first"]["pick_distance_mm"], 0.0004);
    near(&near_hit["first"]["surface_point_world_mm"][0], 2.5);
}

#[test]
fn drilled_away_journal_surface_cannot_supply_an_axis_pick() {
    let mut doc = design();
    doc["parts"][0]["features"]
        .as_array_mut()
        .unwrap()
        .push(json!(
            {"id":"cross_drill","op":"holes","diameter":1,"axis":[1,0,0],"centers":[[0,0,5]]}
        ));
    let (_, m) = build(&doc);
    let e = axes::inspect(
        &m,
        "spindle",
        ("shaft", [2., 0., 5.]),
        ("bearing", [2.5, 0., 5.]),
        0.001,
    )
    .unwrap_err();
    let message = format!("{e:#}");
    assert!(
        message.contains("misses every trimmed cylindrical face"),
        "{message}"
    );
    let g = axes::inspect(
        &m,
        "spindle",
        ("shaft", [2., 0., 6.]),
        ("bearing", [2.5, 0., 5.]),
        0.001,
    )
    .unwrap();
    near(&g["first"]["diameter_mm"], 4.);
}

fn cli(dir: &Path, args: &[&str], success: bool) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_cadex"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(out.status.success(), success, "{v}");
    assert_eq!(v["ok"], success, "{v}");
    v
}

#[test]
fn direct_cli_and_rejected_installation_check_identify_the_same_measured_faces() {
    let mut doc = design();
    doc["assemblies"][0]["instances"][1]["translation"][0] = json!(0.3);
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("assembly.json"),
        serde_json::to_vec(&doc).unwrap(),
    )
    .unwrap();
    let direct = cli(
        dir.path(),
        &[
            "axes",
            "assembly.json",
            "bench",
            "left/shaft",
            "left/bearing",
            "--first-point",
            "2",
            "0",
            "99",
            "--second-point",
            "2.5",
            "0",
            "5",
        ],
        true,
    );
    let geometry = &direct["result"];
    near(&geometry["axis_offset_mm"], 0.3);
    near(&geometry["axis_angle_deg"], 0.);
    let check = cli(
        dir.path(),
        &["check-report", "assembly.json", "journal_offset"],
        true,
    );
    assert_eq!(check["result"]["status"], "failed");
    assert_eq!(check["result"]["geometry"], *geometry);
    let enforced = cli(dir.path(), &["validate", "assembly.json"], false);
    assert_eq!(enforced["check"], check["result"]);
    for word in ["journal_offset", "left/shaft", "left/bearing"] {
        assert!(enforced["error"].as_str().unwrap().contains(word));
    }
}
