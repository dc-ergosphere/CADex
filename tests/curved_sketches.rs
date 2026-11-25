use cadex::{
    parts::solve_sketch,
    project::{Model, Project},
};
use serde_json::{Value, json};
use std::f64::consts::PI;

fn design() -> Project {
    serde_json::from_str(include_str!("../examples/curved-linkage.json")).unwrap()
}
fn solve(p: &Project) -> Value {
    solve_sketch(
        &p.parts[0]["features"][0]["profile"]["sketch"],
        &json!(p.parameters),
    )
    .unwrap()
}
fn near(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() < tol, "{a} vs {b}")
}
#[test]
fn pitch_drives_unequal_radius_tangent_contacts_and_exact_sweeps() {
    let mut project = design();
    for pitch in [72., 96.] {
        project.parameters.insert("pin_pitch".into(), json!(pitch));
        let sk = solve(&project);
        assert_eq!(sk["status"], "fully_constrained");
        assert_eq!(sk["rank"], 24);
        assert_eq!(sk["dof"], 0);
        assert_eq!(sk["equations"], 32);
        let angle = (4_f64 / pitch).asin();
        near(
            sk["points"]["outlinea1"][0].as_f64().unwrap(),
            56. / pitch,
            1e-6,
        );
        near(
            sk["curves"]["outlinefirst_arc"]["sweep_deg"]
                .as_f64()
                .unwrap(),
            -(PI + 2. * angle).to_degrees(),
            1e-6,
        );
        near(
            sk["curves"]["outlinesecond_arc"]["sweep_deg"]
                .as_f64()
                .unwrap(),
            -(PI - 2. * angle).to_degrees(),
            1e-6,
        );
        assert_eq!(sk["tangencies"].as_object().unwrap().len(), 8);
        for t in sk["tangencies"].as_object().unwrap().values() {
            near(t["mismatch_deg"].as_f64().unwrap(), 0., 1e-5);
        }
        let outer = 24. * (pitch * pitch - 16.).sqrt()
            + (196. * (PI + 2. * angle) + 100. * (PI - 2. * angle)) / 2.;
        let volume = 6. * (outer - 2. * pitch - 61. * PI);
        let model = Model::build(&project).unwrap();
        near(
            model.shape("link_plate").unwrap().0[0].volume(),
            volume,
            1e-4,
        );
    }
}
#[test]
fn graph_rank_and_branch_guard_materialization() {
    let mut p = design();
    let s = &mut p.parts[0]["features"][0]["profile"]["sketch"];
    s["constraints"]
        .as_array_mut()
        .unwrap()
        .retain(|r| r["id"] != "slotb1_tangent");
    let result = solve(&p);
    assert_eq!(result["status"], "underconstrained");
    assert_eq!(result["dof"], 1);
    assert!(format!("{:#}", Model::build(&p).err().unwrap()).contains("underconstrained"));
    let mut p = design();
    p.parts[0]["features"][0]["profile"]["sketch"]["constraints"]
        .as_array_mut()
        .unwrap()
        .push(
            json!({"id":"wrong_pitch","kind":"distance","a":"outlinea","b":"outlineb","value":78}),
        );
    let result = solve(&p);
    assert_eq!(result["status"], "unsatisfied");
    assert!(
        result["constraint_residuals"]["wrong_pitch"]
            .as_f64()
            .unwrap()
            > 0.1
    );
    let mut disconnected = design();
    disconnected.parts[0]["features"][0]["profile"]["sketch"]["loops"]["outline"]
        .as_array_mut()
        .unwrap()
        .swap(0, 1);
    assert!(format!("{:#}", Model::build(&disconnected).err().unwrap()).contains("disconnected"));
}
fn quarter() -> Value {
    json!({"points":{"c":[0,0],"a":[1,0],"b":[0,1],"p":[1,-2]},
        "curves":{"round":{"kind":"arc","center":"c","from":"a","to":"b","radius":1,"sweep":"ccw"},
                  "leg":{"kind":"line","from":"a","to":"p"}},
        "constraints":[{"kind":"fix","point":"c","at":[0,0]},{"kind":"fix","point":"a","at":[1,0]},
            {"kind":"fix","point":"b","at":[0,1]},{"kind":"fix","point":"p","at":[1,-2]},
            {"id":"join","kind":"tangent","line":"leg","arc":"round","at":"a","sense":"opposed"}]})
}
#[test]
fn opposed_traversal_and_long_clockwise_arc_have_explicit_branches() {
    let mut s = quarter();
    let run = |spec: &Value| solve_sketch(spec, &json!({})).unwrap();
    let short = run(&s);
    assert_eq!(short["status"], "fully_constrained");
    near(
        short["curves"]["round"]["sweep_deg"].as_f64().unwrap(),
        90.,
        1e-9,
    );
    s["constraints"][4]["sense"] = json!("aligned");
    assert_eq!(run(&s)["status"], "unsatisfied");
    s["curves"]["round"]["sweep"] = json!("cw");
    let long = run(&s);
    assert_eq!(long["status"], "fully_constrained");
    near(
        long["curves"]["round"]["sweep_deg"].as_f64().unwrap(),
        -270.,
        1e-9,
    );
    near(
        long["curves"]["round"]["midpoint"][0].as_f64().unwrap(),
        -0.5_f64.sqrt(),
        1e-8,
    );
    s["constraints"][4]["at"] = json!("b");
    assert!(
        format!("{:#}", solve_sketch(&s, &json!({})).unwrap_err())
            .contains("shared named endpoint")
    );
}
#[test]
fn near_linear_arc_fails_at_native_resolution() {
    let angle = 1e-6_f64;
    let (a, b) = (
        [100_000., 0.],
        [100_000. * angle.cos(), 100_000. * angle.sin()],
    );
    let s = json!({"points":{"c":[0,0],"a":a,"b":b},"curves":{"sliver":{"kind":"arc","from":"a","to":"b","center":"c","radius":100_000.,"sweep":"ccw"}},
        "constraints":[{"kind":"fix","point":"c","at":[0,0]},{"kind":"fix","point":"a","at":a},{"kind":"fix","point":"b","at":b}]});
    assert!(format!("{:#}", solve_sketch(&s, &json!({})).unwrap_err()).contains("sagitta"));
}
