use cadex::{
    inspection,
    project::{Model, Project},
};
use glam::{DMat4, DQuat, DVec3};
use serde_json::{Value, json};

fn fixture() -> Project {
    serde_json::from_str(include_str!("../examples/rotary-index-fixture.json")).unwrap()
}
fn req(p: &mut Project, range: [f64; 2], budget: usize) -> &mut Value {
    let c = p
        .checks
        .iter_mut()
        .find(|c| c["id"] == "operating_sector")
        .unwrap();
    c["rotation"]["from_deg"] = json!(range[0]);
    c["rotation"]["to_deg"] = json!(range[1]);
    c["max_evaluations"] = json!(budget);
    c
}
fn report(p: &Project) -> anyhow::Result<Value> {
    Model::build(p)?.check_report(p, "operating_sector")
}
fn n(v: &Value) -> f64 {
    v.as_f64().unwrap()
}
fn near(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() < tol, "{a} vs {b}")
}
fn vec3(v: &Value) -> DVec3 {
    DVec3::from(serde_json::from_value::<[f64; 3]>(v.clone()).unwrap())
}

#[test]
fn installed_native_sector_covers_the_interval_and_reports_the_true_tilted_joint() {
    let p = fixture();
    let r = report(&p).unwrap();
    assert_eq!(r["status"], "certified");
    let q = DQuat::from_axis_angle(DVec3::new(1., -2., 3.).normalize(), 31_f64.to_radians());
    near(
        (vec3(&r["pivot_world_mm"]) - (DVec3::new(31., -24., 42.) + q * DVec3::new(50., 15., 20.)))
            .length(),
        0.,
        1e-8,
    );
    near((vec3(&r["axis_world"]) - q * DVec3::Z).length(), 0., 1e-8);
    assert_eq!(r["current_deg"], 7.5);
    assert_eq!(r["moving_occurrence"], "left/arm/blade");
    let mut end = -50.;
    for interval in r["intervals"].as_array().unwrap() {
        near(n(&interval["range_deg"][0]), end, 1e-12);
        end = n(&interval["range_deg"][1]);
        assert!(n(&interval["lower_bound_mm"]) >= 1.);
    }
    near(end, 45., 1e-12);
    assert!(n(&r["radius_bound_mm"]) >= 32_f64.hypot(4.));
    assert!(r["samples"].as_array().unwrap().len() > 2);
}
#[test]
fn coarse_clear_angles_miss_interior_contact_and_full_turn_aliases_cannot_certify() {
    let mut p = fixture();
    req(&mut p, [-50., 170.], 65);
    let r = report(&p).unwrap();
    assert_eq!(r["status"], "failed");
    let angle = n(&r["closest_observed"]["angle_deg"]);
    assert!(angle > 65. && angle < 115.);
    assert!(n(&r["closest_observed"]["intersection_volume_mm3"]) > 0.);
    for position in [-50., 5., 60., 115., 170., angle] {
        let spec = p
            .assemblies
            .iter_mut()
            .find(|a| a["id"] == "index_station")
            .unwrap();
        spec["parameters"]["angle_deg"] = json!(position);
        let m = Model::build(&p).unwrap();
        let pair =
            inspection::clearance(&m, "index_fixture", "left/arm/blade", "left/post").unwrap();
        if position == angle {
            near(
                n(&pair["intersection_volume_mm3"]),
                n(&r["closest_observed"]["intersection_volume_mm3"]),
                1e-6,
            );
        } else {
            assert!(n(&pair["distance_mm"]) > 1., "{position}: {pair}");
        }
    }
    req(&mut p, [0., 720.], 2);
    let low = report(&p).unwrap();
    assert_eq!(low["status"], "indeterminate");
    req(&mut p, [0., 720.], 65);
    assert_eq!(report(&p).unwrap()["status"], "failed");
}
#[test]
fn validates_physical_dependencies_budget_and_existing_mate_limits() {
    let mut p = fixture();
    req(&mut p, [-50., 45.], 2);
    let low = report(&p).unwrap();
    assert_eq!(low["status"], "indeterminate");
    assert_eq!(low["reason"], "evaluation_budget");
    let mut p = fixture();
    let c = req(&mut p, [-50., 45.], 4);
    c["second"] = json!("left/handle");
    assert!(format!("{:#}", report(&p).unwrap_err()).contains("Exactly one"));
    let c = req(&mut p, [-50., 45.], 4);
    c["first"] = json!("left_twin/arm/blade");
    c["second"] = json!("left/handle");
    let r = report(&p).unwrap();
    assert_eq!(r["status"], "certified");
    assert_eq!(r["moving_occurrence"], "left/handle");
    let c = req(&mut p, [-50., 45.], 4);
    c["second"] = json!("left/post");
    assert!(format!("{:#}", report(&p).unwrap_err()).contains("Exactly one"));
    let c = req(&mut p, [-50., 45.], 4);
    c["rotation"]["revolute"] = json!("left/slide");
    assert!(format!("{:#}", report(&p).unwrap_err()).contains("revolute joint"));
    let mut p = fixture();
    req(&mut p, [-721., 45.], 4);
    assert!(format!("{:#}", report(&p).unwrap_err()).contains("outside joint limits"));
}

#[test]
fn tiny_sectors_of_distant_stations_match_freshly_rebuilt_poses() {
    for x in [1_000_031., -999_969.] {
        let mut p = fixture();
        let root = p
            .assemblies
            .iter_mut()
            .find(|a| a["id"] == "index_fixture")
            .unwrap();
        root["instances"][0]["translation"][0] = json!(x);
        for offset in [0.0000008, -0.0000008] {
            let angle = 7.5 + offset;
            let c = req(&mut p, [angle, angle + 1e-12], 2);
            c["minimum_mm"] = json!(15.8);
            let r = report(&p).unwrap();
            assert_eq!(r["status"], "failed");
            let mut posed = p.clone();
            let station = posed
                .assemblies
                .iter_mut()
                .find(|a| a["id"] == "index_station")
                .unwrap();
            station["parameters"]["angle_deg"] = json!(angle);
            let native = inspection::clearance(
                &Model::build(&posed).unwrap(),
                "index_fixture",
                "left/arm/blade",
                "left/post",
            )
            .unwrap();
            let expected = 24. * angle.to_radians().cos() - 8.;
            near(n(&native["distance_mm"]), expected, 1e-7);
            for s in r["samples"].as_array().unwrap() {
                near(n(&s["distance_mm"]), n(&native["distance_mm"]), 1e-7);
            }
        }
    }
}

#[test]
fn rigid_placements_preserve_small_signed_and_half_turn_rotations() {
    let center = DVec3::new(1e6, -2e6, 3e6);
    let delta = DVec3::new(2., 3., 4.);
    let shape = cadex::kernel::Shape(vec![cadrum::Solid::cube(
        cadrum::DVec3::from_array((center - delta).to_array()),
        cadrum::DVec3::from_array((center + delta).to_array()),
    )]);
    let axis = DVec3::new(1., 2., -3.).normalize();
    for angle in [
        0.,
        1.4e-8,
        -1.4e-8,
        8e-13,
        -8e-13,
        std::f64::consts::PI - 1e-8,
        std::f64::consts::PI,
        std::f64::consts::PI + 1e-8,
    ] {
        let m =
            DMat4::from_translation(DVec3::new(3., -8., 19.)) * DMat4::from_axis_angle(axis, angle);
        let placed = shape.transformed(m.transpose().to_cols_array()).unwrap();
        let actual = DVec3::from_array(placed.0[0].center().to_array());
        near(actual.distance(m.transform_point3(center)), 0., 3e-8);
    }
}
