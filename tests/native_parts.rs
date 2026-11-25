use cadex::parts;
use cadrum::{DVec3, Solid, SurfaceKind};
use parts::{build_part, evaluate_datums, value};
use serde_json::{Value, json};
use std::f64::consts::PI;

fn make(features: Value) -> anyhow::Result<Solid> {
    build_part(&json!({"id":"test","features":features}))
}

#[test]
fn revise_dimensioned_rectangle() {
    let sketch = json!({"points":{"a":[-0.1,0.1],"b":[19.5,0.2],"c":[20.1,9.9],"d":[0.2,10.2]},
        "constraints":[{"kind":"fix","point":"a","at":[0,0]},
            {"kind":"horizontal","a":"a","b":"b"},{"kind":"vertical","a":"b","b":"c"},
            {"kind":"horizontal","a":"c","b":"d"},{"kind":"vertical","a":"d","b":"a"},
            {"id":"width","kind":"delta_x","a":"a","b":"b","value":"width"},
            {"id":"height","kind":"delta_y","a":"a","b":"d","value":"height"}]});
    for (width, height) in [(20, 10), (36, 17)] {
        let params = json!({"width":width,"height":height});
        let solved = parts::solve_sketch(&sketch, &params).unwrap();
        assert_eq!(solved["status"], "fully_constrained");
        assert_eq!(solved["dof"], 0);
        let solid = build_part(
            &json!({"id":"plate","parameters":params,"features":[{"id":"plate","op":"extrude",
                    "profile":{"sketch":sketch,"loop":["a","b","c","d"]},"length":2}]}),
        )
        .unwrap();
        close(solid.volume(), (width * height * 2) as f64);
    }
}

#[test]
fn distinguish_free_points_from_conflicting_dimensions() {
    let mut sketch = json!({"points":{"a":[0,0],"b":[2,2]},"constraints":[]});
    let free = parts::solve_sketch(&sketch, &json!({})).unwrap();
    assert_eq!(free["status"], "underconstrained");
    assert_eq!(free["dof"], 4);
    sketch["constraints"] = json!([{"kind":"fix","point":"a","at":[0,0]},
        {"kind":"horizontal","a":"a","b":"b"},{"kind":"distance","a":"a","b":"b","value":2}]);
    let solved = parts::solve_sketch(&sketch, &json!({})).unwrap();
    assert_eq!(solved["status"], "fully_constrained");
    sketch["constraints"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"extra","kind":"distance","a":"a","b":"b","value":4}));
    let conflict = parts::solve_sketch(&sketch, &json!({})).unwrap();
    assert_eq!(conflict["status"], "unsatisfied");
    close(
        conflict["constraint_residuals"]["extra"].as_f64().unwrap(),
        1.,
    );
}

#[test]
fn exact_arc_slot_with_inner_loop() {
    let collar = make(json!([{"id":"obround","op":"extrude","length":6,
        "profile":{"outer":{"start":[0,-5],"segments":[
            {"to":[20,-5]},{"via":[25,0],"to":[20,5]},
            {"to":[0,5]},{"via":[-5,0],"to":[0,-5]}]},
            "holes":[{"diameter":4,"center":[10,0]}]}}]))
    .unwrap();
    close(collar.volume(), 6. * (200. + PI * (25. - 4.)));
    assert!(!collar.contains(DVec3::new(10., 0., 3.)));
}

#[test]
fn conical_loft() {
    let transition = make(json!([{"id":"transition","op":"loft","ruled":true,
        "sections":[{"profile":{"diameter":20}},
                    {"origin":[0,0,40],"profile":{"diameter":10}}]}]))
    .unwrap();
    close(transition.volume(), PI * 40. / 3. * (100. + 50. + 25.));
}

#[test]
fn circular_sweep_along_quarter_bend() {
    // A round bar of radius 2 following a 90 degree bend of radius 20.
    let s = (0.5_f64).sqrt() * 20.;
    let bar = make(json!([{"id":"bend","op":"sweep","profile":{"diameter":4},
        "plane":"XZ","origin":[20,0,0],
        "path":{"start":[20,0,0],"segments":[{"via":[s,s,0],"to":[0,20,0]}]}}]))
    .unwrap();
    close(bar.volume(), 4. * PI * (PI * 20. / 2.));
}

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-6,
        "got {actual}, expected {expected}"
    );
}

#[test]
fn fastener_circle_tracks_revised_bolt_diameter() {
    for d in [48, 56] {
        let flange=build_part(&json!({"id":"flange","parameters":{"bolt_circle":d},"features":[
            {"id":"stock","op":"cylinder","diameter":80,"length":10},
            {"id":"first","op":"holes","diameter":6,"centers":[["bolt_circle/2",0,10]],"axis":[0,0,-1],
             "counterbore":{"diameter":10,"depth":4}},
            {"id":"circle","op":"circular_pattern","count":6,"source":"first"}
        ]})).unwrap();
        close(
            flange.volume(),
            PI * (1600. * 10. - 6. * (9. * 6. + 25. * 4.)),
        );
        for i in 0..6 {
            let a = i as f64 * PI / 3.;
            let ctr = DVec3::new(a.cos(), a.sin(), 0.) * (d as f64 * 0.5);
            assert!(!flange.contains(ctr + DVec3::Z * 5.));
            assert!(flange.contains(ctr + DVec3::X * 4. + DVec3::Z * 3.));
            assert!(!flange.contains(ctr + DVec3::X * 4. + DVec3::Z * 8.));
        }
    }
}

#[test]
fn mirrored_countersink_with_parameterized_pitch() {
    let solid = make(json!([
        {"id":"blank","op":"box","size":[60,40,8]},
        {"id":"tap","op":"holes","diameter":4,"centers":[[10,10,8]],"axis":[0,0,-1],"depth":6,
          "countersink":{"diameter":10,"angle":90}},
        {"id":"row","op":"linear_pattern","source":"tap","count":3,"step":[15,0,0]},
        {"id":"opposite","op":"mirror","source":"tap","origin":[0,20,0],"normal":[0,1,0]}
    ]))
    .unwrap();
    let one_hole = PI * (4. * 3. + (25. + 10. + 4.));
    close(solid.volume(), 60. * 40. * 8. - 4. * one_hole);
    for (x, y) in [(10., 10.), (25., 10.), (40., 10.), (10., 30.)] {
        assert!(solid.contains(DVec3::new(x, y, 1.)));
        assert!(!solid.contains(DVec3::new(x, y, 3.)));
        assert!(!solid.contains(DVec3::new(x + 4., y, 7.5)));
    }
}

#[test]
fn shell_an_open_instrument_tray() {
    let tray = make(json!([
        {"id":"volume","op":"box","size":[60,40,12]},
        {"id":"walls","op":"shell","thickness":-2,"open_faces_at":[[30,20,12]]}
    ]))
    .unwrap();
    close(tray.volume(), 60. * 40. * 12. - 56. * 36. * 10.);
    assert!(tray.contains(DVec3::new(30., 20., 1.)));
    assert!(!tray.contains(DVec3::new(30., 20., 3.)));
}

#[test]
fn mounting_plate_revision_and_step_round_trip() {
    for (width, thickness) in [(100, 8), (140, 12)] {
        let plate = build_part(&json!({"id":"plate","parameters":{"w":width,"t":thickness},"features":[
            {"id":"stock","op":"box","size":["w",60,"t"]},
            {"id":"bolt_holes","op":"holes","diameter":6.6,"centers":[[10,10,0],[10,50,0],["w-10",10,0],["w-10",50,0]]}
        ]})).unwrap();
        let volume = (width as f64 * 60. - 4. * PI * 3.3_f64.powi(2)) * thickness as f64;
        close(plate.volume(), volume);
        let mut bytes = Vec::new();
        Solid::write_step([&plate], &mut bytes).unwrap();
        let read = Solid::read_step(&mut bytes.as_slice()).unwrap();
        assert_eq!(read.len(), 1);
        close(read[0].volume(), volume);
        let mut centers: Vec<_> = read[0]
            .iter_face()
            .filter_map(|f| f.surface())
            .filter_map(|s| {
                if let SurfaceKind::Cylinder { radius } = s.kind {
                    close(radius, 3.3);
                    Some((s.origin.x.round() as i32, s.origin.y.round() as i32))
                } else {
                    None
                }
            })
            .collect();
        centers.sort();
        assert_eq!(
            centers,
            vec![(10, 10), (10, 50), (width - 10, 10), (width - 10, 50)]
        );
    }
}

#[test]
fn stepped_bushing() {
    let bushing = make(json!([
        {"id":"turn","op":"revolve","profile":[[0,0],[12,0],[12,4],[7,4],[7,30],[0,30]]},
        {"id":"bore","op":"holes","diameter":8,"centers":[[0,0,-200]]}
    ]))
    .unwrap();
    close(bushing.volume(), PI * (144. * 4. + 49. * 26. - 16. * 30.));
}

#[test]
fn blind_cross_drill() {
    let bracket=make(json!([
        {"id":"angle","op":"extrude","plane":"XZ","length":-20,"profile":[[0,0],[40,0],[40,5],[5,5],[5,30],[0,30]]},
        {"id":"cross_drill","op":"holes","diameter":4,"axis":[1,0,0],"depth":3,"centers":[[0,10,20]]}
    ])).unwrap();
    close(bracket.volume(), 20. * (40. * 5. + 25. * 5.) - PI * 4. * 3.);
    assert!(!bracket.contains(DVec3::new(1., 10., 20.)));
    assert!(bracket.contains(DVec3::new(4., 10., 20.)));
}

#[test]
fn edge_finish() {
    let boss = make(json!([
        {"id":"plate","op":"box","size":[30,30,5]},
        {"id":"boss","op":"cylinder","diameter":12,"length":3,"origin":[15,15,5]},
        {"id":"edge","op":"chamfer","distance":1,"edges_at":[[9,15,8]]}
    ]))
    .unwrap();
    close(
        boss.volume(),
        30. * 30. * 5. + PI * (2. * 36. + (36. + 30. + 25.) / 3.),
    );
}

#[test]
fn report_failing_feature() {
    for bad in [
        json!({"id":"bad","op":"box","size":[2,2,2],"mdoe":"cut"}),
        json!({"id":"bad","op":"box","size":[2,2,2],"origin":[30,0,0]}),
        json!({"id":"bad","op":"holes","diameter":1,"centers":[[20,0,0]]}),
        json!({"id":"bad","op":"fillet","radius":1,"edges_at":[[0,0,0]]}),
        json!({"id":"bad","op":"extrude","length":2,"profile":[[0,0],[5,5],[5,0],[0,5]]}),
    ] {
        let result = make(json!([{"id":"stock","op":"box","size":[10,10,10]},bad]));
        assert!(format!("{:#}", result.expect_err("feature must fail")).contains("test.bad"));
    }
}

#[test]
fn arithmetic_and_datums() {
    close(
        value(&json!(" -(w - 4)/2+3*4+1e-2 "), &json!({"w":10})).unwrap(),
        9.01,
    );
    close(value(&json!("9-5-1"), &json!({})).unwrap(), 3.);
    for raw in [
        "1/0", "unknown", "1e999", "a[2]", "2**5", "2 3", "2e", "1 + )",
    ] {
        assert!(value(&json!(raw), &json!({})).is_err(), "{raw}");
    }
    let datums =
        evaluate_datums(&json!({"parameters":{"w":10},"datums":{"end":{"origin":["w/2",0,0]}}}))
            .unwrap();
    close(datums["end"]["origin"][0].as_f64().unwrap(), 5.);
}

#[test]
fn reject_voids_outside_the_stock_and_overlapping_curves() {
    for holes in [
        json!([{"diameter":5,"center":[8,0]}]),
        json!([{"diameter":5,"center":[3,0]}]),
        json!([{"diameter":3,"center":[0,0]},{"diameter":3,"center":[1,0]}]),
        json!([{"diameter":4},{"diameter":2}]),
    ] {
        let result = make(
            json!([{"id":"bad","op":"extrude","length":3,"profile":{"outer":{"diameter":10},"holes":holes}}]),
        );
        assert!(result.is_err(), "invalid {holes} was accepted");
    }
    let crossing = json!({"start":[0,0],"segments":[{"to":[15,15]},{"to":[0,12]},{"to":[10,0]}]});
    assert!(make(json!([{"id":"crossing","op":"extrude","length":3,"profile":crossing}])).is_err());
    let clockwise = json!([[0, 0], [0, 5], [10, 5], [10, 0]]);
    close(
        make(json!([{"id":"cw","op":"extrude","length":3,"profile":clockwise}]))
            .unwrap()
            .volume(),
        150.,
    );
}
