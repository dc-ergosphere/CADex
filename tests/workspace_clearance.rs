use cadex::project::{Model, Project};
use serde_json::{Value, json};

fn machine() -> Value {
    let datums = json!({"X":{"z":[1,0,0],"x":[0,1,0]},"Y":{"z":[0,1,0],"x":[0,0,1]}});
    json!({
        "format":"cadex/1","units":"mm",
        "parameters":{"q":1,"r":2,"wall_x":4.86,"wall_y":14.74,"wall_z":0},
        "parts":[
            {"id":"guide","datums":datums,"features":[{"id":"body","op":"box","origin":[0,-20,-1],"size":[22,2,1]}]},
            {"id":"tip","datums":datums,"features":[{"id":"body","op":"box","origin":[-0.4,-0.4,-0.4],"size":[0.8,0.8,0.8]}]}],
        "assemblies":[
            {"id":"cross","datums":datums,"instances":[{"id":"rail","ref":"guide"},
                {"id":"shoe","ref":"tip","mate":{"to":"rail","target":"Y","source":"Y","joint":{"kind":"slider","position":{"expr":"r"},"limits":[0,20]}}}]},
            {"id":"table","instances":[{"id":"bed","ref":"guide"},
                {"id":"carriage","ref":"cross","mate":{"to":"bed","target":"X","source":"X","joint":{"kind":"slider","position":{"expr":"q"},"limits":[0,20]}}},
                {"id":"peg","ref":"tip","translation":[{"expr":"wall_x"},{"expr":"wall_y"},{"expr":"wall_z"}]}]}],
        "checks":[{"id":"cutout_gap","ref":"table","metric":"workspace_clearance_mm","minimum_mm":0.12,"first":"carriage/shoe","second":"peg",
            "travels":[{"slider":"carriage","from_mm":0,"to_mm":20},{"slider":"carriage/shoe","from_mm":0,"to_mm":20}]}]
    })
}
fn report(doc: &Value) -> anyhow::Result<Value> {
    let p: Project = serde_json::from_value(doc.clone())?;
    Model::build(&p)?.check_report(&p, "cutout_gap")
}
fn value(v: &Value) -> f64 {
    v.as_f64().unwrap()
}
fn independent_pose(doc: &Value, q: f64, r: f64) -> Value {
    let mut pos = doc.clone();
    pos["parameters"]["q"] = json!(q);
    pos["parameters"]["r"] = json!(r);
    pos["checks"][0]["metric"] = json!("clearance_mm");
    pos["checks"][0]["minimum"] = json!(0);
    let fields = pos["checks"][0].as_object_mut().unwrap();
    for key in ["minimum_mm", "travels", "max_evaluations"] {
        fields.remove(key);
    }
    report(&pos).unwrap()["geometry"].clone()
}

#[test]
fn interior_collision_has_a_rebuildable_witness_although_all_four_corners_clear() {
    let doc = machine();
    for x in [0., 20.] {
        for y in [0., 20.] {
            assert!(value(&independent_pose(&doc, x, y)["distance_mm"]) > 4.);
        }
    }
    let result = report(&doc).unwrap();
    assert_eq!(result["status"], "failed", "{result}");
    assert_eq!(result["reason"], "measured_violation");
    assert!(result["evaluations"].as_u64().unwrap() > 1);
    let sample = &result["closest_observed"];
    let pos = &sample["positions_mm"];
    let fresh = independent_pose(&doc, value(&pos[0]), value(&pos[1]));
    for key in ["distance_mm", "intersection_volume_mm3"] {
        assert!(
            (value(&sample[key]) - value(&fresh[key])).abs() < 1e-8,
            "{key} {sample} {fresh}"
        );
    }
    assert!(value(&fresh["intersection_volume_mm3"]) > 0. || value(&fresh["distance_mm"]) < 0.12);
    let p: Project = serde_json::from_value(doc).unwrap();
    let failure = Model::build(&p)
        .unwrap()
        .checks(&p)
        .unwrap_err()
        .to_string();
    assert!(
        failure.contains("cutout_gap") && failure.contains("rectangle"),
        "{failure}"
    );
}

#[test]
fn enclosing_boxes_certify_every_pose_including_the_boundary_using_installed_units() {
    let mut doc = machine();
    doc["parameters"]["wall_z"] = json!(2);
    doc["checks"][0]["minimum_mm"] = json!(1.19);
    doc["checks"][0]["max_evaluations"] = json!(1);
    let r = report(&doc).unwrap();
    assert_eq!(r["status"], "certified", "{r}");
    let lower = value(&r["lower_bound_mm"]);
    assert!(lower > 1.1999 && lower <= 1.2);
    assert_eq!(r["evaluations"], 1);
    let fresh = independent_pose(&doc, 4.86, 14.74);
    assert!((value(&fresh["distance_mm"]) - 1.2).abs() < 1e-8);
    doc["checks"][0]["first"] = json!("peg");
    doc["checks"][0]["second"] = json!("carriage/shoe");
    let reversed = report(&doc).unwrap();
    assert_eq!(reversed["status"], "certified");
    assert_eq!(
        r["axes"][0]["moves_first"],
        reversed["axes"][0]["moves_second"]
    );
    assert!((value(&reversed["lower_bound_mm"]) - lower).abs() < 1e-9);
}

#[test]
fn unresolved_cells_and_invalid_mobility_or_ranges_have_distinct_diagnostics() {
    let mut doc = machine();
    doc["checks"][0]["max_evaluations"] = json!(1);
    let r = report(&doc).unwrap();
    assert_eq!(r["status"], "indeterminate");
    assert_eq!(
        r["least_proven_rectangle_mm"],
        json!([[0., 20.], [0., 20.]])
    );
    assert!(value(&r["closest_observed"]["distance_mm"]) > 1.);
    for (path, replacement, error) in [
        (
            "/checks/0/travels/1/slider",
            json!("carriage"),
            "distinct physical sliders",
        ),
        (
            "/checks/0/travels/0/to_mm",
            json!(21),
            "outside joint limits",
        ),
        ("/checks/0/travels/0/from_mm", json!(20), "strictly less"),
        ("/checks/0/max_evaluations", json!(0), "at least one"),
        ("/checks/0/first", json!("carriage/rail"), "must carry"),
        ("/checks/0/second", json!("carriage/shoe"), "distinct leaf"),
    ] {
        let mut copy = doc.clone();
        *copy.pointer_mut(path).unwrap() = replacement;
        let message = format!("{:#}", report(&copy).unwrap_err());
        assert!(message.contains(error), "{message}");
    }
}

#[test]
fn common_parent_translation_cancels_in_the_bound_but_moves_both_world_witnesses() {
    let mut doc = machine();
    doc["assemblies"][0]["instances"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"peg","ref":"tip","translation":[0,14.74,2]}));
    doc["checks"][0]["second"] = json!("carriage/peg");
    doc["checks"][0]["minimum_mm"] = json!(1.19);
    let r = report(&doc).unwrap();
    assert_eq!(r["status"], "certified", "{r}");
    assert_eq!(r["axes"][0]["moves_first"], true);
    assert_eq!(r["axes"][0]["moves_second"], true);
    let s = &r["closest_observed"];
    let fresh = independent_pose(
        &doc,
        value(&s["positions_mm"][0]),
        value(&s["positions_mm"][1]),
    );
    for which in ["witness_first_mm", "witness_second_mm"] {
        assert!((value(&s[which][0]) - 10.).abs() <= 0.40001);
        for i in 0..3 {
            assert!((value(&s[which][i]) - value(&fresh[which][i])).abs() < 1e-7);
        }
    }
}

#[test]
fn opposing_carriages_in_a_tilted_station_report_witnesses_in_the_root_frame() {
    let mut doc = machine();
    doc["assemblies"][0]["instances"][1]["mate"]["joint"]["position"] = json!(2);
    let rows = doc["assemblies"][1]["instances"].as_array_mut().unwrap();
    rows.push(json!({"id":"cross_rail","ref":"guide","translation":[8,-10,0]}));
    rows.push(json!({"id":"second_slide","ref":"tip","mate":{
        "to":"cross_rail","target":"Y","source":"Y",
        "joint":{"kind":"slider","position":{"expr":"r"},"limits":[0,20]}}}));
    doc["assemblies"].as_array_mut().unwrap().push(json!({
        "id":"installed","instances":[{"id":"unit","ref":"table","translation":[103,-54,19],
        "rotation":{"axis":[1,2,3],"degrees":37}}]
    }));
    let check = &mut doc["checks"][0];
    check["ref"] = json!("installed");
    check["first"] = json!("unit/carriage/shoe");
    check["second"] = json!("unit/second_slide");
    check["travels"][0]["slider"] = json!("unit/carriage");
    check["travels"][1]["slider"] = json!("unit/second_slide");
    let r = report(&doc).unwrap();
    assert_eq!(r["status"], "failed", "{r}");
    assert_eq!(r["axes"][1]["moves_first"], false);
    assert_eq!(r["axes"][1]["moves_second"], true);
    let sample = &r["closest_observed"];
    let q = value(&sample["positions_mm"][0]);
    let t = value(&sample["positions_mm"][1]);
    assert!((q - 8.).abs() < 1. && (t - 12.).abs() < 1.);
    let fresh = independent_pose(&doc, q, t);
    for field in ["distance_mm", "intersection_volume_mm3"] {
        assert!((value(&sample[field]) - value(&fresh[field])).abs() < 1e-7);
    }
    assert!(value(&sample["witness_first_mm"][0]) > 100.);
    assert!(value(&sample["witness_second_mm"][1]) < 0.);
}
