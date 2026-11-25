use cadex::{
    integrity,
    project::{self, Model},
    step,
};
use cadrum::{DVec3, Solid};
use serde_json::json;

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
