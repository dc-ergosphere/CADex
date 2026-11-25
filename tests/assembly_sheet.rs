use cadex::{
    assembly_sheet::prepare,
    project::{Model, Project},
};
use serde_json::json;

fn fixture() -> Project {
    serde_json::from_str(include_str!("../examples/fixture.json")).unwrap()
}

#[test]
fn explosion_composes_subassembly_and_leaf_offsets_and_indexes_parts() {
    let p = fixture();
    let model = Model::build(&p).unwrap();
    let sheet = p
        .drawings
        .iter()
        .find(|s| s["id"] == "installation_sheet")
        .unwrap();
    let (exploded, draw) = prepare(&p, &model, sheet).unwrap();
    let real = model.shape("inspection_fixture").unwrap();
    assert!((real.bounds()[5] - 22.).abs() < 1e-5);
    assert!((exploded.bounds()[2] + 22.9).abs() < 1e-5);
    assert!((exploded.bounds()[5] - 56.).abs() < 1e-5);
    assert!((exploded.volume() - real.volume()).abs() < 1e-5);
    assert_eq!(
        draw["parts_list"][3],
        json!({"item":4,"ref":"locator_pin","quantity":2,"number":"IF-102","description":"Headed locator pin"})
    );
    assert_eq!(draw["balloons"][0]["item"], 1);
    assert_eq!(draw["balloons"][0]["anchor"], json!([50., 52.]));
    assert_eq!(sheet["parts_list"], true);
    assert!(
        model
            .clashes("inspection_fixture")
            .unwrap()
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn world_point_uses_operating_pose_before_explosion() {
    let p = fixture();
    let model = Model::build(&p).unwrap();
    let spec = json!({"ref":"inspection_fixture","exploded":{"upper":[1,2,3]},
        "balloons":[{"path":"upper/disc","world_point":[50,18.1,20],"view":"front","offset_mm":[10,-6]}]});
    let (_, sheet) = prepare(&p, &model, &spec).unwrap();
    assert_eq!(sheet["balloons"][0]["anchor"], json!([51., 23.]));
}

#[test]
fn bad_paths_off_surface_points_and_occluded_labels_fail() {
    let p = fixture();
    let model = Model::build(&p).unwrap();
    for (spec, expected) in [
        (
            json!({"ref":"inspection_fixture","exploded":{"upp":[0,0,10]}}),
            "does not exist",
        ),
        (
            json!({"ref":"inspection_fixture","balloons":[{"path":"upper","point":[0,0,0],"view":"front","offset_mm":[3,5]}]}),
            "leaf occurrence",
        ),
        (
            json!({"ref":"inspection_fixture","balloons":[{"path":"base","point":[20,30,10],"view":"top","offset_mm":[3,5]}]}),
            "misses a surface",
        ),
        (
            json!({"ref":"inspection_fixture","balloons":[{"path":"upper/disc","point":[0,11.9,6],"view":"front","offset_mm":[3,5]}]}),
            "is hidden",
        ),
        (
            json!({"ref":"inspection_fixture","parts_list":"yes"}),
            "true or false",
        ),
        (json!({"ref":"check_disc","parts_list":true}), "assembly id"),
    ] {
        let err = prepare(&p, &model, &spec)
            .err()
            .expect("invalid sheet was accepted")
            .to_string();
        assert!(err.contains(expected), "{spec}: {err}");
    }
}
