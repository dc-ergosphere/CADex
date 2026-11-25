use cadex::project::{Model, Project};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn machine() -> Value {
    json!({
        "format":"cadex/1","units":"mm",
        "parameters":{"wall_x":7.31,"wall_y":1.,"stroke":20},
        "parts":[
            {"id":"plate","datums":{"rail":{"z":[1,0,0],"x":[0,1,0]}},
                "features":[{"id":"plate","op":"box","origin":[0,-8,0],"size":[20,1,1]}]},
            {"id":"tip","features":[{"id":"body","op":"box","origin":[-0.05,-0.05,-0.05],
                "size":[0.1,0.1,0.1]}]},
            {"id":"wall","features":[{"id":"wall","op":"box","origin":[0,-0.5,-0.5],
                "size":[0.035,1,1]}]}],
        "assemblies":[
            {"id":"head","datums":{"tilted":{"z":[0,1,0]}},
                "instances":[{"id":"tip","ref":"tip"}]},
            {"id":"stage","parameters":{"position":2.5},"instances":[
                {"id":"base","ref":"plate"},
                {"id":"carriage","ref":"head","mate":{"to":"base","target":"rail","source":"tilted",
                    "joint":{"kind":"slider","position":"position","limits":[0,"stroke"]}}},
                {"id":"auxiliary","ref":"tip","mate":{"to":"carriage"}},
                {"id":"barrier","ref":"wall","translation":[{"expr":"wall_x"},{"expr":"wall_y"},0]}]},
            {"id":"machine","instances":[
                {"id":"left","ref":"stage","translation":[20,10,12],"rotation":{"axis":[0,0,1],"degrees":90}},
                {"id":"right","ref":"stage","translation":[80,0,0]}]}],
        "drawings":[{"id":"tip_detail","ref":"tip","title":"Carriage tip"}],
        "checks":[{"id":"tip_guard_gap","metric":"travel_clearance_mm","ref":"machine",
            "first":"left/carriage/tip","second":"left/barrier","minimum_mm":0.2,
            "travel":{"slider":"left/carriage","from_mm":0,"to_mm":{"expr":"stroke"}}}]
    })
}

fn inspect(doc: &Value) -> anyhow::Result<Value> {
    let project: Project = serde_json::from_value(doc.clone())?;
    Model::build(&project)?.check_report(&project, "tip_guard_gap")
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

#[test]
fn thin_obstacle_reports_interior_pose_confirmed_by_independent_placement() {
    let mut doc = machine();
    doc["parameters"]["wall_y"] = json!(0);
    doc["checks"][0]["minimum_mm"] = json!(0.02);
    let report = inspect(&doc).unwrap();
    assert_eq!(report["status"], "failed", "{report}");
    let pose = num(&report["closest_observed"]["position_mm"]);
    assert!((pose - 7.31).abs() < 0.11, "{report}");
    // Four uniformly spaced intervals would miss this obstruction.
    for p in [0., 5., 10., 15., 20., pose] {
        doc["assemblies"][1]["parameters"]["position"] = json!(p);
        let project: Project = serde_json::from_value(doc.clone()).unwrap();
        let model = Model::build(&project).unwrap();
        let native =
            cadex::inspection::clearance(&model, "machine", "left/carriage/tip", "left/barrier")
                .unwrap();
        if p == pose {
            assert!(
                (num(&native["distance_mm"]) - num(&report["closest_observed"]["distance_mm"]))
                    .abs()
                    < 1e-7
            );
            assert!(
                (num(&native["intersection_volume_mm3"])
                    - num(&report["closest_observed"]["intersection_volume_mm3"]))
                .abs()
                    < 1e-9
            );
        } else {
            assert!(num(&native["distance_mm"]) > 2.);
        }
    }
}

#[test]
fn certifies_nested_rigid_slider_and_its_mated_dependents_in_both_input_orders() {
    let mut doc = machine();
    for (first, second) in [
        ("left/carriage/tip", "left/barrier"),
        ("left/barrier", "left/auxiliary"),
        ("left/carriage/tip", "right/carriage/tip"),
    ] {
        doc["checks"][0]["first"] = json!(first);
        doc["checks"][0]["second"] = json!(second);
        let r = inspect(&doc).unwrap();
        assert_eq!(r["status"], "certified", "{r}");
        assert!(num(&r["lower_bound_mm"]) >= 0.2);
        assert!(num(&r["axis_world"][0]).abs() < 1e-12);
        assert!((num(&r["axis_world"][1]) - 1.).abs() < 1e-12);
        if second == "left/barrier" {
            // The closest points are 0.45 mm apart when their X spans overlap.
            assert!(num(&r["lower_bound_mm"]) <= 0.450001);
            assert!(num(&r["closest_observed"]["distance_mm"]) >= 0.449999);
            assert!(r["evaluations"].as_u64().unwrap() > 2);
        }
    }
}

#[test]
fn unresolved_or_unsupported_motion_cannot_pass() {
    let mut doc = machine();
    doc["checks"][0]["max_evaluations"] = json!(2);
    let r = inspect(&doc).unwrap();
    assert_eq!(r["status"], "indeterminate", "{r}");
    assert_eq!(r["reason"], "evaluation_budget");
    assert_eq!(r["least_proven_interval_mm"], json!([0., 20.]));
    assert!(num(&r["closest_observed"]["distance_mm"]) > 0.2);
    for (key, value, expected) in [
        (
            "second",
            json!("left/auxiliary"),
            "Exactly one checked leaf",
        ),
        (
            "first",
            json!("right/carriage/tip"),
            "Exactly one checked leaf",
        ),
        ("first", json!("left/carriage"), "Unknown leaf occurrence"),
        ("minimum_mm", json!(0), "positive minimum_mm"),
        ("max_evaluations", json!(1), "both endpoints"),
        (
            "travel",
            json!({"slider":"left/base","from_mm":0,"to_mm":5}),
            "must have a slider",
        ),
        (
            "travel",
            json!({"slider":"left/carriage","from_mm":0,"to_mm":21}),
            "outside joint limits",
        ),
        (
            "travel",
            json!({"slider":"left/carriage","from_mm":8,"to_mm":5}),
            "strictly less",
        ),
        (
            "travel",
            json!({"parameter":"position","from_mm":0,"to_mm":20}),
            "unknown field",
        ),
    ] {
        let mut invalid = doc.clone();
        invalid["checks"][0][key] = value;
        let e = format!("{:#}", inspect(&invalid).unwrap_err());
        assert!(e.contains("tip_guard_gap") && e.contains(expected), "{e}");
    }
    doc["assemblies"][1]["instances"][1]["mate"]["joint"]["kind"] = json!("revolute");
    assert!(format!("{:#}", inspect(&doc).unwrap_err()).contains("must have a slider"));
}

#[test]
fn repeated_stage_keeps_its_independent_physical_coordinate() {
    let mut doc = machine();
    // The first carriage runs along world Y. At its authored 2.5 mm the
    // second instance's tip is centred at [20, 17.31, 12] and stays there.
    doc["assemblies"][2]["instances"][1]["translation"] = json!([17.5, 17.31, 12.]);
    doc["checks"][0]["second"] = json!("right/carriage/tip");
    doc["checks"][0]["minimum_mm"] = json!(0.02);
    let r = inspect(&doc).unwrap();
    assert_eq!(r["status"], "failed", "{r}");
    let observed = &r["closest_observed"];
    assert!((num(&observed["position_mm"]) - 7.31).abs() < 0.12, "{r}");
    for (i, coordinate) in [20., 17.31, 12.].iter().enumerate() {
        assert!(
            (num(&observed["witness_second_mm"][i]) - coordinate).abs() <= 0.050001,
            "{r}"
        );
    }
}

fn cli(dir: &Path, args: &[&str], ok: bool) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_cadex"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    let body: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output.status.success(), ok, "{body}");
    assert_eq!(body["ok"], ok, "{body}");
    body
}

fn slotted_stage() -> Value {
    let mut doc = machine();
    doc["parameters"]["slot_end"] = json!(21);
    doc["parts"][2]["features"] = json!([
        {"id":"blank","op":"box","origin":[-1,-2,-0.5],"size":[24,4,1]},
        {"id":"through_slot","op":"box","mode":"cut","origin":[-0.75,-0.7,-0.6],
         "size":["slot_end+0.75",1.4,1.2]}
    ]);
    doc["assemblies"][1]["instances"][3]["translation"] = json!([0, 0, 0]);
    doc
}

#[test]
fn validate_preview_and_package_enforce_the_same_requirement_and_expose_evidence() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let mut doc = slotted_stage();
    let bytes = serde_json::to_vec_pretty(&doc).unwrap();
    fs::write(dir.join("m.json"), &bytes).unwrap();
    let get = |args: &[&str], ok| cli(dir, args, ok);
    let report = get(&["check-report", "m.json", "tip_guard_gap"], true)["result"].clone();
    assert_eq!(report["status"], "certified");
    assert_eq!(
        get(&["validate", "m.json"], true)["result"]["checks"][0],
        report
    );
    assert_eq!(
        get(&["package", "m.json", "good"], true)["result"]["manifest"]["validation"]["checks"][0],
        report
    );
    let edits = json!([{"op":"parameter.set","name":"slot_end","value":20.1}]);
    fs::write(
        dir.join("short-slot.json"),
        serde_json::to_vec(&edits).unwrap(),
    )
    .unwrap();
    let attempted = get(&["apply", "m.json", "short-slot.json", "--preview"], false);
    assert_eq!(attempted["check"]["status"], "failed", "{attempted}");
    assert_eq!(attempted["check"]["closest_observed"]["position_mm"], 20.);
    assert!((num(&attempted["check"]["closest_observed"]["distance_mm"]) - 0.05).abs() < 1e-7);
    let first = &attempted["check"]["closest_observed"]["witness_first_mm"];
    let second = &attempted["check"]["closest_observed"]["witness_second_mm"];
    let witness_spacing = (0..3)
        .map(|i| (num(&first[i]) - num(&second[i])).powi(2))
        .sum::<f64>()
        .sqrt();
    assert!((witness_spacing - 0.05).abs() < 1e-7);
    for field in [
        "tip_guard_gap",
        "left/carriage/tip",
        "left/barrier",
        "20.0 mm",
    ] {
        assert!(
            attempted["error"].as_str().unwrap().contains(field),
            "{attempted}"
        );
    }
    assert_eq!(
        get(&["apply", "m.json", "short-slot.json"], false)["check"],
        attempted["check"]
    );
    assert_eq!(fs::read(dir.join("m.json")).unwrap(), bytes);
    doc["parameters"]["slot_end"] = json!(20.1);
    fs::write(dir.join("bad.json"), serde_json::to_vec(&doc).unwrap()).unwrap();
    let failed = get(&["check-report", "bad.json", "tip_guard_gap"], true)["result"].clone();
    assert_eq!(failed, attempted["check"]);
    assert_eq!(get(&["validate", "bad.json"], false)["check"], failed);
    assert_eq!(
        get(&["package", "bad.json", "invalid"], false)["check"],
        failed
    );
    assert!(!dir.join("invalid").exists());
    doc = slotted_stage();
    doc["checks"][0]["max_evaluations"] = json!(2);
    fs::write(
        dir.join("unresolved.json"),
        serde_json::to_vec(&doc).unwrap(),
    )
    .unwrap();
    let unresolved = get(&["validate", "unresolved.json"], false);
    assert_eq!(
        unresolved["check"]["status"], "indeterminate",
        "{unresolved}"
    );
    assert_eq!(
        get(&["package", "unresolved.json", "unknown"], false)["check"],
        unresolved["check"]
    );
    assert!(!dir.join("unknown").exists());
}
