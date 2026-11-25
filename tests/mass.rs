use cadex::{
    mass,
    project::{Model, Project},
};
use serde_json::json;

#[test]
fn asymmetric_assembly_mass_center_and_parallel_axis_inertia() {
    let p:Project=serde_json::from_value(json!({
        "format":"cadex/1","units":"mm",
        "materials":{"test_light":{"name":"Test light stock","density_kg_m3":1000},"test_heavy":{"name":"Test heavy stock","density_kg_m3":2000}},
        "parts":[{"id":"light","material_id":"test_light","features":[{"id":"blank","op":"box","size":[10,20,30]}]},
                 {"id":"heavy","material_id":"test_heavy","features":[{"id":"blank","op":"box","size":[10,20,30]}]}],
        "assemblies":[{"id":"pair","instances":[{"id":"a","ref":"light"},{"id":"b","ref":"heavy","translation":[30,0,0]}]}]
    })).unwrap();
    let model = Model::build(&p).unwrap();
    let report = mass::properties(&p, &model, "pair").unwrap();
    let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-10, "{a} vs {b}");
    near(report["mass_kg"].as_f64().unwrap(), 0.018);
    for (i, n) in [25., 10., 15.].iter().enumerate() {
        near(report["center_mm"][i].as_f64().unwrap(), *n);
    }
    let ixx = 0.018 * (20. * 20. + 30. * 30.) / 12.;
    let iyy = 0.018 * (10. * 10. + 30. * 30.) / 12. + 0.006 * 400. + 0.012 * 100.;
    near(
        report["inertia_at_center_kg_m2"][0][0].as_f64().unwrap(),
        ixx / 1e6,
    );
    near(
        report["inertia_at_center_kg_m2"][1][1].as_f64().unwrap(),
        iyy / 1e6,
    );
}
