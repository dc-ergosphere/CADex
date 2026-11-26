use cadex::parts::build_part;
use cadrum::DVec3;
use serde_json::{Value, json};

fn thread() -> Value {
    json!({
        "id":"form", "op":"helical_thread",
        "major_diameter":6, "minor_diameter":5, "pitch":1, "length":2.375,
        "crest_width":0.125, "root_width":0.25,
        "axis":[1,0,0], "phase_direction":[0,1,0], "phase_deg":90, "origin":[3,4,5]
    })
}

#[test]
fn phase_and_hand_position_real_material_on_a_fractional_thread() {
    let origin = DVec3::new(3., 4., 5.);
    for (hand, sign) in [("right", -1.), ("left", 1.)] {
        let mut form = thread();
        form["hand"] = json!(hand);
        let solid = build_part(&json!({"id":"pin","features":[form]})).unwrap();
        let crest = origin + DVec3::X + 2.9 * DVec3::Z;
        assert!(solid.contains(crest));
        assert!(!solid.contains(crest - 5.8 * DVec3::Z));
        let center = origin + 1.25 * DVec3::X;
        assert!(solid.contains(center + sign * 2.9 * DVec3::Y));
        assert!(!solid.contains(center - sign * 2.9 * DVec3::Y));
        assert!(solid.contains(origin + 2.37 * DVec3::X));
        assert!(!solid.contains(origin + 2.38 * DVec3::X));
    }
}

#[test]
fn threaded_cutter_removes_the_same_phased_volume_from_stock() {
    let mut form = thread();
    form["mode"] = json!("cut");
    let stock = json!({"id":"blank","op":"box","origin":[3,0,1],"size":[2.375,8,8]});
    let solid = build_part(&json!({"id":"nut","features":[stock,form]})).unwrap();
    let center = DVec3::new(4., 4., 5.);
    assert!(!solid.contains(center));
    assert!(!solid.contains(center + 2.9 * DVec3::Z));
    assert!(solid.contains(center - 2.9 * DVec3::Z));
}

#[test]
fn rejects_collapsed_flanks_and_ambiguous_clocking_before_construction() {
    for (field, invalid, reason) in [
        ("minor_diameter", json!(6), "major_diameter"),
        ("crest_width", json!(0.75), "flanks"),
        ("phase_direction", json!([1, 1, 0]), "perpendicular"),
        ("hand", json!("either"), "hand must be"),
        ("major_diameter", json!(1e90), "floating-point resolution"),
    ] {
        let mut form = thread();
        form[field] = invalid;
        let error = build_part(&json!({"id":"pin","features":[form]}))
            .err()
            .unwrap();
        assert!(format!("{error:#}").contains(reason), "{field}: {error:#}");
    }
}
