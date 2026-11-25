use cadex::{
    motion::sweep,
    project::{Model, Project},
};
use serde_json::json;
use std::f64::consts::PI;

fn rotary_slide() -> Project {
    serde_json::from_str(include_str!("../examples/rotary_slide.json")).unwrap()
}

#[test]
fn sampled_stop_detects_overlap_between_clear_endpoints() {
    let p = rotary_slide();
    Model::build(&p).unwrap().checks(&p).unwrap();
    let result = sweep(&p, "rotary_slide", "angle", 0., 180., 4).unwrap();
    assert_eq!(result["sample_count"], 5);
    assert_eq!(result["continuous_collision_detection"], false);
    assert_eq!(result["colliding_samples"], 1);
    assert_eq!(result["first_collision"], json!({"index":2,"position":90.}));
    let peak = &result["largest_pair_overlap"]["contact"];
    assert_eq!(peak["first"], "track");
    assert_eq!(peak["second"], "arm");
    // At 90 degrees the 8 mm wide arm spans the 8 mm stop post. Across
    // the arm's 3 mm thickness the intersection is a complete cylinder.
    assert!((peak["volume_mm3"].as_f64().unwrap() - 48. * PI).abs() < 1e-5);
    assert_eq!(result["samples"][0]["contacts"], json!([]));
    assert_eq!(result["samples"][4]["contacts"], json!([]));
    assert_eq!(p.assemblies[0]["parameters"]["angle"], 0);
}

#[test]
fn slider_relocates_rotary_axis_and_clears_park_stop() {
    let mut p = rotary_slide();
    p.assemblies[0]["parameters"]["travel"] = json!(0.);
    p.assemblies[0]["parameters"]["angle"] = json!(90.);
    let model = Model::build(&p).unwrap();
    let arm = model.shape("rotary_slide").unwrap().0.last().unwrap();
    let bounds = arm.bounding_box();
    let xyz = [bounds[0].to_array(), bounds[1].to_array()];
    for (actual, expected) in xyz.into_iter().flatten().zip([4., 10., 20., 12., 47., 23.]) {
        assert!((actual - expected).abs() < 1e-5, "{xyz:?}");
    }
    let result = sweep(&p, "rotary_slide", "angle", 180., 0., 4).unwrap();
    assert_eq!(result["colliding_samples"], 0);
    assert_eq!(result["samples"][0]["position"], 180.);
    assert_eq!(result["samples"][4]["position"], 0.);
    assert!(result["largest_pair_overlap"].is_null());
    // A moving carriage must carry its revolute axis along. The same arm
    // now strikes the stop at the midpoint of this translational sweep.
    let travel = sweep(&p, "rotary_slide", "travel", 0., 84., 2).unwrap();
    assert_eq!(travel["first_collision"], json!({"index":1,"position":42.}));
    assert_eq!(travel["colliding_samples"], 1);
}

#[test]
fn excessive_travel_and_unknown_parameters_fail_with_context() {
    let p = rotary_slide();
    let error = sweep(&p, "rotary_slide", "travel", 0., 85., 2).unwrap_err();
    let message = format!("{error:#}");
    assert!(
        message.contains("sample 2") && message.contains("outside limits"),
        "{message}"
    );
    assert!(sweep(&p, "rotary_slide", "missing", 0., 1., 1).is_err());
    assert!(sweep(&p, "missing", "travel", 0., 1., 1).is_err());
    assert!(sweep(&p, "rotary_slide", "travel", 0., 1., 0).is_err());
    assert!(sweep(&p, "rotary_slide", "travel", 0., f64::NAN, 1).is_err());
}

#[test]
fn moving_cached_parts_matches_each_independently_rebuilt_pose() {
    let mut project = rotary_slide();
    project.parameters.insert("track_length".into(), json!(116));
    project.parameters.insert("home_angle".into(), json!(15));
    project.parts[0]["parameters"]["travel_length"] = json!("track_length");
    project.assemblies[0]["parameters"]["angle"] = json!("home_angle-15");
    let report = sweep(&project, "rotary_slide", "angle", 0., 180., 8).unwrap();
    for sample in report["samples"].as_array().unwrap() {
        project.assemblies[0]["parameters"]["angle"] = sample["position"].clone();
        let fresh = Model::build(&project).unwrap();
        assert_eq!(fresh.clashes("rotary_slide").unwrap(), sample["contacts"]);
        assert_eq!(
            json!(fresh.shape("rotary_slide").unwrap().bounds()),
            sample["bounds_mm"]
        );
    }
}

#[test]
#[ignore = "manual side-by-side timing of a 33-pose sweep"]
fn compare_sweep_timing() {
    use std::time::Instant;
    let project = rotary_slide();
    let cached = || {
        let start = Instant::now();
        let result = sweep(&project, "rotary_slide", "angle", 0., 180., 32).unwrap();
        (start.elapsed(), result["samples"].clone())
    };
    let fresh = || {
        let start = Instant::now();
        let mut pose = project.clone();
        let mut samples = Vec::new();
        for index in 0..=32 {
            let position = index as f64 * 180. / 32.;
            pose.assemblies[0]["parameters"]["angle"] = json!(position);
            let m = Model::build(&pose).unwrap();
            samples.push(json!({"index":index,"position":position,
                "bounds_mm":m.shape("rotary_slide").unwrap().bounds(),
                "contacts":m.clashes("rotary_slide").unwrap()}));
        }
        (start.elapsed(), json!(samples))
    };
    let mut timings = [Vec::new(), Vec::new()];
    for i in 0..3 {
        let (a, b) = if i % 2 == 0 {
            (cached(), fresh())
        } else {
            let b = fresh();
            (cached(), b)
        };
        assert_eq!(a.1, b.1);
        timings[0].push(a.0);
        timings[1].push(b.0);
    }
    for t in &mut timings {
        t.sort();
    }
    eprintln!(
        "33 poses, median of 3: cached {:?}, fresh {:?}",
        timings[0][1], timings[1][1]
    );
}
