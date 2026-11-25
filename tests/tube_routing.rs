use cadex::{
    parts,
    project::{Model, Project},
    tube_routing,
};
use serde_json::{Value, json};
use std::f64::consts::PI;

fn blank(stations: Value, radii: Value) -> Value {
    json!({"id":"stock","op":"bent_tube","outer_diameter":8,"wall":1,
           "stations":stations,"bend_radii":radii})
}

fn design(f: Value) -> Project {
    serde_json::from_value(json!({"format":"cadex/1","units":"mm","parts":[{"id":"route","features":[f]}],
        "assemblies":[{"id":"stand","instances":[{"id":"left","ref":"route"},
        {"id":"right","ref":"route","translation":[220,0,0],"rotation":{"axis":[0,1,0],"degrees":90}}]}],
        "drawings":[{"id":"detail","ref":"route","number":"WT-14"}]})).unwrap()
}

fn close(a: f64, b: f64, t: f64) {
    assert!((a - b).abs() < t, "{a} versus {b}");
}

#[test]
fn tangent_arc_stock_volume_rolled_planes_and_installed_order() {
    for (end_z, expected_roll) in [(70., 90.), (-70., -90.)] {
        let p = design(blank(
            json!([[0, 0, 0], [50, 0, 0], [50, 75, 0], [50, 75, end_z]]),
            json!([12, 18]),
        ));
        let m = Model::build(&p).unwrap();
        let rows = tube_routing::schedule(&p, &m, "stand").unwrap();
        let r = &rows[0];
        let expected = 50. + 75. + 70. - 2. * (12. + 18.) + (12. + 18.) * PI / 2.;
        close(r["stock_length_mm"].as_f64().unwrap(), expected, 1e-9);
        close(r["total_stock_mm"].as_f64().unwrap(), 2. * expected, 1e-9);
        assert_eq!(r["mark"], "WT-14");
        let ops = r["operations"].as_array().unwrap();
        assert_eq!(ops.len(), 5);
        assert_eq!(ops[1]["roll_deg"], 0.);
        close(ops[3]["roll_deg"].as_f64().unwrap(), expected_roll, 1e-9);
        assert_eq!(ops[1]["plane_normal"], json!([0., 0., 1.]));
        assert_eq!(ops[1]["from_mm"], json!([38., 0., 0.]));
        close(ops[1]["to_mm"][1].as_f64().unwrap(), 12., 1e-10);
        let shape = m.shape("route").unwrap();
        assert_eq!(shape.0.len(), 1);
        close(shape.volume(), expected * PI * (16. - 9.), 1e-4);
        let frames = tube_routing::installed_frames(&p, &m, "stand").unwrap();
        let turned = frames.iter().find(|f| f["path"] == "right").unwrap();
        close(
            turned["bend_planes"][0]["normal_world"][0]
                .as_f64()
                .unwrap(),
            1.,
            1e-9,
        );
        let cuts = cadex::fabrication::cut_list(&p, &m, "stand").unwrap();
        assert_eq!(cuts[0]["total_stock_mm"], r["total_stock_mm"]);
    }
}

#[test]
fn straight_stock_and_coplanar_reverse_bends() {
    for (pts, radii, roll) in [
        (json!([[7, 2, -3], [37, 42, -3]]), json!([]), None),
        (
            json!([[0, 0, 0], [60, 0, 0], [60, 60, 0], [120, 60, 0]]),
            json!([12, 12]),
            Some(180.),
        ),
        (
            json!([[0, 0, 0], [60, 0, 0], [60, 60, 0], [0, 60, 0]]),
            json!([12, 12]),
            Some(0.),
        ),
    ] {
        let p = design(blank(pts, radii));
        let m = Model::build(&p).unwrap();
        let r = tube_routing::schedule(&p, &m, "route").unwrap();
        if let Some(roll) = roll {
            close(
                r[0]["operations"][3]["roll_deg"].as_f64().unwrap(),
                roll,
                1e-8,
            );
        } else {
            assert_eq!(r[0]["operations"].as_array().unwrap().len(), 1);
            assert_eq!(r[0]["stock_length_mm"], 50.);
        }
    }
}

#[test]
fn reject_unresolved_tangents_and_nonlocal_material_intersections() {
    for (pts, radii, needle) in [
        (
            json!([[0, 0, 0], [40, 0, 0], [40, 10, 0], [70, 10, 0]]),
            json!([12, 12]),
            "Insufficient straight",
        ),
        (json!([[0, 0, 0], [0, 0, 0]]), json!([]), "Duplicate"),
        (
            json!([[0, 0, 0], [10, 0, 0], [0, 0, 0]]),
            json!([12]),
            "backtracks",
        ),
        (
            json!([[0, 0, 0], [40, 0, 0], [40, 40, 0]]),
            json!([4]),
            "exceed the outer",
        ),
        (
            json!([
                [0, 0, 0],
                [70, 0, 0],
                [70, 65, 0],
                [30, 65, 0],
                [30, -20, 0]
            ]),
            json!([10, 10, 10]),
            "Nonadjacent",
        ),
    ] {
        let spec = json!({"id":"bad","features":[blank(pts,radii)]});
        let err = parts::build_part(&spec)
            .err()
            .expect("invalid tube was built");
        assert!(format!("{err:#}").contains(needle), "{err:#}");
    }
}

#[test]
fn skew_crossings_use_the_outside_envelope_and_allow_a_resolved_gap() {
    for (height, pass) in [(7., false), (8., false), (8.1, true)] {
        let f = blank(
            json!([
                [0, 0, 0],
                [80, 0, 0],
                [80, 50, 0],
                [80, 50, 35],
                [30, 50, 35],
                [30, 50, height],
                [30, -20, height]
            ]),
            json!([8, 8, 8, 8, 8]),
        );
        let result = parts::build_part(&json!({"id":"line","features":[f]}));
        if pass {
            result.unwrap();
        } else {
            let err = result.err().expect("crossing outer envelopes must fail");
            assert!(format!("{err:#}").contains("Nonadjacent"), "{err:#}");
        }
    }
}
