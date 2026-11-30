use cadex::{
    integrity,
    project::{self, Model},
    step,
};
use cadrum::{DVec3, Solid};
use serde_json::json;

#[test]
fn turned_coupling_with_an_offset_bore_survives_step_reparameterisation() {
    let mut p = project::empty();
    p.parts.push(json!({"id":"coupling","features":[
        {"id":"body","op":"revolve","profile":[[7.05,36],[11,36],[13,38],
            [13,60],[10,68],[10,79],[8,79],[8,62],[0,62],[0,59],[7.05,59]]},
        {"id":"slot","op":"box","mode":"cut","origin":[6,-0.6,35],"size":[12,1.2,25]},
        {"id":"bolt","op":"holes","axis":[1,0,0],"centers":[[-13,8.9,48]],"diameter":4.2}
    ]}));
    let model = Model::build(&p).unwrap();
    let mut bytes = Vec::new();
    step::write(&model, "coupling", &mut bytes).unwrap();
    let reopened = cadex::kernel::Shape(step::read_solids(&bytes).unwrap());
    step::verify_roundtrip(&model, "coupling", &reopened).unwrap();
}

#[test]
fn offset_window_through_two_shallow_cones_preserves_the_turned_wheel_profile() {
    let mut p = project::empty();
    p.parts.push(json!({"id":"wheel","features":[
        {"id":"blank","op":"revolve","profile":[[23,-16],[45,-16],[52,-14],[69,-11],
            [78,-10],[91.7,-10],[91.7,-3.175],[78,-3.175],[69,-5],[52,-7],
            [47,-7],[47,-4],[23,-4]]},
        {"id":"window","op":"holes","diameter":23,"centers":[[59.12829008072235,24.491739671365742,-3.175]]}
    ]}));
    let model = Model::build(&p).unwrap();
    let mut bytes = Vec::new();
    step::write(&model, "wheel", &mut bytes).unwrap();
    let reopened = cadex::kernel::Shape(step::read_solids(&bytes).unwrap());
    step::verify_roundtrip(&model, "wheel", &reopened).unwrap();
}

#[test]
fn square_and_crosswise_tube_copes_preserve_the_rail_and_its_two_mating_cylinders() {
    let mut p = project::empty();
    p.parts.push(json!({"id":"floor_rail","features":[
        {"id":"tube","op":"bent_tube","stations":[[0,0,0],[-575,0,0]],
            "outer_diameter":25.4,"wall":1.651,"bend_radii":[]},
        {"id":"upright","op":"cylinder","mode":"cut","origin":[0,0,-110],
            "axis":[0,0,1],"diameter":31.75,"length":220},
        {"id":"crossmember","op":"cylinder","mode":"cut","origin":[0,-840,0],
            "axis":[0,1,0],"diameter":25.4,"length":1300}
    ]}));
    let model = Model::build(&p).unwrap();
    let mut bytes = Vec::new();
    step::write(&model, "floor_rail", &mut bytes).unwrap();
    let reopened = cadex::kernel::Shape(step::read_solids(&bytes).unwrap());
    step::verify_roundtrip(&model, "floor_rail", &reopened).unwrap();
    let source = &model.shape("floor_rail").unwrap().0[0];
    let result = &reopened.0[0];
    assert_eq!(source.iter_face().count(), result.iter_face().count());
    assert_eq!(source.iter_edge().count(), result.iter_edge().count());
}

#[test]
fn double_mitred_rounded_box_section_preserves_the_cut_ends_and_placed_solid() {
    let mut project = project::empty();
    project.parts.push(json!({
        "id":"bulkhead", "features":[{
            "id":"member", "op":"tube_member", "length":430, "width":25.4,
            "height":25.4, "wall":1.651, "outside_radius":3.3,
            "start_miter_deg":45, "end_miter_deg":-45
        }]
    }));
    project.assemblies.push(json!({"id":"frame","instances":[{
        "id":"installed", "ref":"bulkhead",
        "rotation":{"axis":[1,0,0],"degrees":90}, "translation":[10,320,57]
    }]}));
    let model = Model::build(&project).unwrap();
    for id in ["bulkhead", "frame"] {
        let mut bytes = Vec::new();
        step::write(&model, id, &mut bytes).unwrap();
        let reopened = cadex::kernel::Shape(step::read_solids(&bytes).unwrap());
        step::verify_roundtrip(&model, id, &reopened).unwrap();
        let original = &model.shape(id).unwrap().0[0];
        let solid = &reopened.0[0];
        assert_eq!(original.iter_face().count(), solid.iter_face().count());
        assert_eq!(original.iter_edge().count(), solid.iter_edge().count());
        assert!(original.center().distance(solid.center()) < 1e-6);
        assert!((original.volume() - solid.volume()).abs() < 1e-4);
    }
}

#[test]
fn cross_drilled_conveyor_roller_exports_alone_and_as_repeated_located_occurrences() {
    let mut p = project::empty();
    p.parts.push(json!({
        "id":"roller_sleeve", "parameters":{"roller_face":120}, "features":[
            {"id":"turn_od","op":"cylinder","diameter":40,"length":"roller_face"},
            {"id":"bore","op":"holes","diameter":18,"centers":[[0,0,0]]},
            {"id":"pin_bore","op":"holes","diameter":3,"centers":[[0,0,5]],"axis":[1,0,0]}
        ]
    }));
    p.assemblies.push(json!({"id":"conveyor", "instances":[
        {"id":"drive","ref":"roller_sleeve","rotation":{"axis":[1,0,0],"degrees":-90},"translation":[0,0,49]},
        {"id":"tail","ref":"roller_sleeve","rotation":{"axis":[1,0,0],"degrees":-90},"translation":[300,0,49]}
    ]}));
    for length in [120, 170] {
        p.parts[0]["parameters"]["roller_face"] = json!(length);
        let model = Model::build(&p).unwrap();
        for id in ["roller_sleeve", "conveyor"] {
            let mut step = Vec::new();
            step::write(&model, id, &mut step).unwrap();
            // This separate consumer uses cadrum directly after the export completes.
            // The concurrent import/round-trip tests exercise CADex's shared reader.
            let result = Solid::read_step(&mut step.as_slice()).unwrap();
            let source = &model.shape(id).unwrap().0;
            assert_eq!(result.len(), source.len());
            for s in &result {
                integrity::validate(s).unwrap();
                let pre = source
                    .iter()
                    .find(|original| original.center().distance(s.center()) < 1e-6)
                    .unwrap();
                assert!((pre.volume() - s.volume()).abs() < 1e-4);
                assert!((pre.area() - s.area()).abs() < 1e-4);
                assert_eq!(pre.iter_face().count(), s.iter_face().count());
                assert_eq!(pre.iter_edge().count(), s.iter_edge().count());
            }
            let mut exchanged = cadex::kernel::Shape(result);
            step::verify_roundtrip(&model, id, &exchanged).unwrap();
            exchanged.0[0] = exchanged.0[0].clone().translate(DVec3::new(0.001, 0., 0.));
            assert!(step::verify_roundtrip(&model, id, &exchanged).is_err());
        }
    }
}
