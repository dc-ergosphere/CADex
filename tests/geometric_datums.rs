use base64::{Engine, engine::general_purpose::STANDARD};
use cadex::{
    geometric_datums::report,
    project::{Model, Project, empty},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn pallet() -> Project {
    serde_json::from_str(include_str!("../examples/tooling-pallet.json")).unwrap()
}
fn val(v: &Value) -> f64 {
    v.as_f64().unwrap()
}
fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} versus {b}")
}
fn src(p: &mut Project, bytes: &[u8]) -> String {
    let hash = format!("{:x}", Sha256::digest(bytes));
    p.step_assets.insert(hash.clone(), STANDARD.encode(bytes));
    p.parts.iter_mut().find(|s| s["id"] == "payload").unwrap()["source"]["step_asset"] =
        json!(hash);
    hash
}
fn payload(p: &Project) -> Value {
    let m = Model::build(p).unwrap();
    report(p, &m, "tilted_fixture", "mount", Some("station/plate")).unwrap()
}
#[test]
fn trimmed_surfaces_follow_supplier_and_table_revisions_in_a_nested_mount() {
    let mut p = pallet();
    let base = payload(&p);
    assert_eq!(base["frame_local"]["origin_mm"], json!([-25., 0., 0.]));
    assert_eq!(base["selection_local"]["axis"]["diameter_mm"], 12.);
    let initial_hash = base["source"]["step_asset"].as_str().unwrap();
    for bytes in [
        include_bytes!("fixtures/pallet-reordered.step").as_slice(),
        include_bytes!("fixtures/pallet-extra-hole.step").as_slice(),
    ] {
        let hash = src(&mut p, bytes);
        assert_ne!(hash, initial_hash);
        let trial = payload(&p);
        for key in ["frame_local", "frame_world"] {
            assert_eq!(base[key], trial[key]);
        }
    }
    let rev = src(&mut p, include_bytes!("fixtures/pallet-revised.step"));
    for (key, value) in [
        ("table_t", 18),
        ("payload_height", 12),
        ("register_diameter", 10),
        ("bush_od", 14),
    ] {
        p.parameters.insert(key.into(), json!(value));
    }
    let m = Model::build(&p).unwrap();
    assert_eq!(m.clashes("tilted_fixture").unwrap(), json!([]));
    let r = report(&p, &m, "tilted_fixture", "mount", Some("station/plate")).unwrap();
    assert_eq!(r["source"]["step_asset"], rev);
    near(val(&r["selection_local"]["axis"]["diameter_mm"]), 14.);
    near(val(&r["frame_local"]["origin_mm"][2]), 2.25);
    for i in 0..3 {
        near(
            val(&r["frame_world"]["origin_mm"][i]) - val(&base["frame_world"]["origin_mm"][i]),
            4. * val(&r["frame_world"]["z"][i]),
        );
        near(
            val(&r["selection_world"]["axis"]["plane_intersection_mm"][i]),
            val(&r["frame_world"]["origin_mm"][i]),
        );
    }
    p.parameters.insert("install_side".into(), json!(-1));
    let flipped = payload(&p);
    near(val(&flipped["frame_local"]["x"][0]), -1.);
    near(val(&flipped["frame_local"]["origin_mm"][0]), 25.);
    for i in 0..3 {
        near(
            val(&flipped["frame_world"]["origin_mm"][i]),
            val(&r["frame_world"]["origin_mm"][i]),
        );
    }
}
fn small() -> Project {
    let mut p = empty();
    let mut part = pallet().parts.remove(0);
    part.as_object_mut().unwrap().remove("material_id");
    part["parameters"] = json!({"table_t":14});
    part["datums"].as_object_mut().unwrap().remove("right");
    p.parts.push(part);
    p
}
#[test]
fn selectors_reject_flips_missing_faces_ambiguity_and_invalid_clocking() {
    for (pointer, value, error) in [
        ("/plane/outward", json!([0, 0, -1]), "flipped"),
        ("/plane/from", json!([60, 10, 48]), "Ambiguous"),
        ("/axis/max_mm", json!(2), "misses all trimmed"),
        ("/axis/sense", json!("shaft"), "opposite bore/shaft"),
        ("/axis/diameter_range_mm", json!([7, 8]), "outside"),
        ("/axis/from", json!([-25, 0, 14]), "Ambiguous"),
        ("/clock", json!({"vector":[0,0,5]}), "parallel"),
        ("/clock/axis/from", json!([-25, 0, 10]), "same centre"),
        ("/axis/direction", json!([0, 0, 1]), "misses all trimmed"),
    ] {
        let mut p = small();
        *p.parts[0]["datums"]["left"].pointer_mut(pointer).unwrap() = value;
        let detail = format!("{:#}", Model::build(&p).err().unwrap());
        assert!(detail.contains(error), "{pointer}: {detail}");
    }
}
#[test]
fn deleted_feature_wrong_first_face_and_angled_cylinder_are_diagnosed() {
    let mut p = small();
    p.parts[0]["features"]
        .as_array_mut()
        .unwrap()
        .retain(|f| f["id"] != "register_seats");
    let error = format!("{:#}", Model::build(&p).err().unwrap());
    assert!(error.contains("outside"), "{error}");
    let mut p = small();
    p.parts[0]["datums"]["left"]["axis"]["from"] = json!([0, 10, 40]);
    p.parts[0]["datums"]["left"]["axis"]["direction"] = json!([0, 0, -1]);
    p.parts[0]["datums"]["left"]["axis"]["max_mm"] = json!(50);
    let error = format!("{:#}", Model::build(&p).err().unwrap());
    assert!(error.contains("must be a cylinder"), "{error}");
    let mut p = small();
    p.parts[0]["features"][1]["axis"] = json!([0.1, 0, -1]);
    let error = format!("{:#}", Model::build(&p).err().unwrap());
    assert!(error.contains("Cylinder axis tilt"), "{error}");
    p.parts[0]["datums"]["left"]["max_tilt_deg"] = json!(6);
    let m = Model::build(&p).unwrap();
    let r = report(&p, &m, "table", "left", None).unwrap();
    near(
        val(&r["selection_local"]["axis"]["axis_tilt_deg"]),
        0.1_f64.atan().to_degrees(),
    );
    near(val(&r["frame_local"]["origin_mm"][0]), -25.);
    assert_eq!(r["frame_local"]["z"], json!([0., 0., 1.]));
}

#[test]
fn small_datum_tilt_is_measured_against_the_specified_angle() {
    let mut p = small();
    let lean = 4e-7_f64.to_radians();
    p.parts[0]["features"][1]["axis"] = json!([lean.sin(), 0., -lean.cos()]);
    p.parts[0]["datums"]["left"]["max_tilt_deg"] = json!(3e-7);
    let err = format!("{:#}", Model::build(&p).err().unwrap());
    assert!(err.contains("Cylinder axis tilt"), "{err}");
    p.parts[0]["datums"]["left"]["max_tilt_deg"] = json!(5e-7);
    let model = Model::build(&p).unwrap();
    let r = report(&p, &model, "table", "left", None).unwrap();
    let measured = val(&r["selection_local"]["axis"]["axis_tilt_deg"]);
    assert!((measured - 4e-7).abs() < 1e-11, "{measured}");
    p.parts[0]["datums"]["left"]["plane"]["outward"] = json!([2. * lean.sin(), 0., lean.cos()]);
    let err = format!("{:#}", Model::build(&p).err().unwrap());
    assert!(err.contains("plane outward normal"), "{err}");
}
