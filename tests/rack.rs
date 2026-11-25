use cadex::{
    gears::rack,
    project::{Model, Project},
};
use cadrum::{DVec3, SurfaceKind};
use serde_json::{Value, json};
use std::f64::consts::PI;

fn dims() -> Value {
    json!({"teeth":8,"module":1.25,"width":5,"base_height":4,"root_radius":0.3,"backlash":0.16})
}
fn report(project: &Project) -> Value {
    Model::build(project)
        .unwrap()
        .check_report(project, "mesh")
        .unwrap()
}
fn close(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() < tol, "{a} versus {b}");
}
fn mesh() -> Project {
    let mut rack = dims();
    rack["op"] = json!("spur_rack");
    rack["id"] = json!("teeth");
    serde_json::from_value(json!({"format":"cadex/1","units":"mm","parameters":{"module":1.25},
    "parts":[{"id":"bar","features":[rack]},{"id":"gear","features":[{"id":"teeth","op":"spur_gear","module":1.25,"teeth":20,"width":5,"backlash":0.16}]}],
    "assemblies":[{"id":"pair","instances":[{"id":"rack","ref":"bar"},{"id":"pinion","ref":"gear",
    "translation":[4.*PI*1.25,12.5,0],"rotation":{"axis":[0,0,1],"degrees":-90}}]},
    {"id":"machine","instances":[{"id":"station","ref":"pair","translation":[-10,13,45],"rotation":{"axis":[1,2,3],"degrees":37}}]}],
    "checks":[{"id":"mesh","metric":"rack_mesh","ref":"machine","rack":{"occurrence":"station/rack","feature":"teeth"},
    "pinion":{"occurrence":"station/pinion","feature":"teeth"},"minimum_end_margin":{"expr":"2*module"}}]})).unwrap()
}

#[test]
fn native_rack_has_two_straight_flanks_and_two_correct_tangent_root_rounds_per_tooth() {
    let mut spec = dims();
    spec["origin"] = json!([4, 7, -2]);
    let solid = rack::build(&spec, &json!({})).unwrap();
    let mut flanks = 0;
    let mut rounds = 0;
    for face in solid.iter_face() {
        let s = face.surface().unwrap();
        match s.kind {
            SurfaceKind::Plane => {
                let n = face.project(face.center()).1;
                if n.x.abs() > 0.1 && n.y.abs() > 0.1 {
                    close(n.y.abs(), 20f64.to_radians().sin(), 1e-7);
                    close(n.z, 0., 1e-7);
                    flanks += 1;
                }
            }
            SurfaceKind::Cylinder { radius } => {
                close(radius, 0.3, 1e-7);
                rounds += 1;
            }
            _ => panic!("Unexpected rack surface"),
        }
    }
    assert_eq!((flanks, rounds), (16, 16));
    let center = 4. + PI * 1.25 / 2.;
    let half = (PI * 1.25 - 0.16) / 4.;
    for x in [center - half, center + half] {
        let p = DVec3::new(x, 7., 0.);
        let error = solid
            .iter_face()
            .map(|f| f.project(p).0.distance(p))
            .fold(f64::INFINITY, f64::min);
        close(error, 0., 1e-7);
    }
    let mut sharp = dims();
    sharp["root_radius"] = json!(0);
    let sharp = rack::build(&sharp, &json!({})).unwrap();
    assert!(solid.volume() > sharp.volume());
}

#[test]
fn degenerate_lands_rounds_counts_and_coordinates_are_rejected() {
    for (key, bad) in [
        ("teeth", json!(0)),
        ("teeth", json!(257)),
        ("teeth", json!(1.5)),
        ("root_radius", json!(0.8)),
        ("root_radius", json!(-0.2)),
        ("base_height", json!(0)),
        ("module", json!(1e90)),
        ("pressure_angle_deg", json!(60)),
        ("backlash", json!(3.2)),
        ("width", json!(-2)),
        ("origin", json!([0, 0, 1e18])),
    ] {
        let mut spec = dims();
        spec[key] = bad;
        assert!(rack::build(&spec, &json!({})).is_err(), "{key}");
    }
}

#[test]
fn mesh_measurements_follow_nested_placement_and_allow_a_reversed_pinion() {
    let mut p = mesh();
    let measured = report(&p);
    assert_eq!(measured["status"], "passed", "{measured}");
    close(
        measured["pitch_line_distance_mm"].as_f64().unwrap(),
        12.5,
        1e-7,
    );
    close(
        measured["actual_clearance"]["distance_mm"]
            .as_f64()
            .unwrap(),
        0.08 * 20f64.to_radians().cos(),
        3e-5,
    );
    // A half-turn about X reverses the Z axis. For 20 teeth both Y directions are tooth centres.
    p.assemblies[0]["instances"][1]["rotation"] = json!({"axis":[1,0,0],"degrees":180});
    p.assemblies[0]["instances"][1]["translation"][2] = json!(5);
    let flipped = report(&p);
    assert_eq!(flipped["status"], "passed", "{flipped}");
}

#[test]
fn a_half_pitch_error_and_wrong_pressure_angle_are_identified() {
    let mut p = mesh();
    p.parts[0]["features"][0]["pressure_angle_deg"] = json!(22);
    p.assemblies[0]["instances"][1]["rotation"]["degrees"] = json!(-81);
    let wrong = report(&p);
    let failed = wrong["failed_criteria"].as_array().unwrap();
    assert!(
        failed.contains(&json!("pressure_angle"))
            && failed.contains(&json!("index_phase"))
            && failed.contains(&json!("solid_interference")),
        "{wrong}"
    );
    assert!(
        wrong["actual_clearance"]["intersection_volume_mm3"]
            .as_f64()
            .unwrap()
            > 0.01
    );
}

#[test]
fn mismatched_module_and_displaced_pitch_line_fail_even_when_axes_are_parallel() {
    let mut p = mesh();
    p.parts[0]["features"][0]["module"] = json!(1.2);
    p.assemblies[0]["instances"][1]["translation"][1] = json!(12.9);
    let measured = report(&p);
    let failed = measured["failed_criteria"].as_array().unwrap();
    assert!(
        failed.contains(&json!("module")) && failed.contains(&json!("pitch_line_distance")),
        "{measured}"
    );
    close(measured["axis_tilt_deg"].as_f64().unwrap(), 0., 1e-7);
}

#[test]
fn missing_teeth_face_width_and_finite_rack_ends_fail_their_own_criteria() {
    let mut p = mesh();
    p.parts[0]["features"].as_array_mut().unwrap().push(json!({"id":"plane_off_teeth","op":"box","mode":"cut","origin":[-1,-1.6,-1],"size":[34,4,7]}));
    let milled = report(&p);
    assert!(
        milled["failed_criteria"]
            .as_array()
            .unwrap()
            .contains(&json!("rack_flanks")),
        "{milled}"
    );
    p.parts[0]["features"].as_array_mut().unwrap().pop();
    p.assemblies[0]["instances"][1]["translation"] = json!([0, 12.5, -8]);
    let off = report(&p);
    let failed = off["failed_criteria"].as_array().unwrap();
    assert!(
        failed.contains(&json!("face_overlap")) && failed.contains(&json!("finite_rack")),
        "{off}"
    );
}
