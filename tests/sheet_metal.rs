use cadex::{
    parts::build_part,
    sheet_metal::{flat_pattern, write_flat_dxf},
};
use cadrum::DVec3;
use dxf::{Drawing, entities::EntityType, enums::Units};
use serde_json::{Value, json};
use std::f64::consts::FRAC_PI_2;
use std::{fs, process::Command};

fn strip(thickness: f64) -> Value {
    json!({"id":"joggle","parameters":{"t":thickness},"features":[{"id":"fold","op":"bent_strip",
        "thickness":"t","width":30,"legs":[20,12,16],"bends":[90,{"angle":-90,"inner_radius":5,"k_factor":0.45}],
        "inner_radius":3,"k_factor":0.35}]})
}
fn close(n: f64, target: f64) {
    assert!((n - target).abs() < 1e-6, "{n} vs {target}");
}
#[test]
fn joggle_rebuilds_at_two_gauges() {
    for t in [1.2, 2.] {
        let part = strip(t);
        let s = build_part(&part).unwrap();
        let report = flat_pattern(&part, "fold").unwrap();
        let allowance1 = FRAC_PI_2 * (3. + 0.35 * t);
        let allowance2 = FRAC_PI_2 * (5. + 0.45 * t);
        close(
            report["length_mm"].as_f64().unwrap(),
            48. + allowance1 + allowance2,
        );
        close(
            report["bends"][0]["line_x_mm"].as_f64().unwrap(),
            20. + allowance1 * 0.5,
        );
        close(
            report["bends"][1]["line_x_mm"].as_f64().unwrap(),
            32. + allowance1 + allowance2 * 0.5,
        );
        assert_eq!(report["bends"][0]["direction"], "UP");
        assert_eq!(report["bends"][1]["direction"], "DOWN");
        close(s.volume(), 30. * t * (48. + FRAC_PI_2 * (8. + t)));
        // The final leg points along +X at a height set by two radii and the middle straight.
        assert!(s.contains(DVec3::new(38., 15., 20. + t * 1.5)));
        assert!(!s.contains(DVec3::new(38., 15., 20. + t * 3.)));
        close(s.bounding_box()[1].x, 44. + t);
    }
}
#[test]
fn dxf_has_one_cut_contour_and_two_identified_bend_lines() {
    let mut bytes = Vec::new();
    let report = write_flat_dxf(&strip(2.), "fold", &mut bytes).unwrap();
    let d = Drawing::load(&mut bytes.as_slice()).unwrap();
    assert_eq!(d.header.default_drawing_units, Units::Millimeters);
    let mut bends = vec![];
    let mut cuts = 0;
    let mut labels = 0;
    for e in d.entities() {
        match &e.specific {
            EntityType::LwPolyline(p) => {
                assert_eq!(e.common.layer, "CUT");
                assert!(p.is_closed());
                assert_eq!(p.vertices.len(), 4);
                close(p.vertices[2].x, report["length_mm"].as_f64().unwrap());
                close(p.vertices[2].y, 30.);
                cuts += 1;
            }
            EntityType::Line(l) => {
                close(l.p1.x, l.p2.x);
                close(l.p1.y, 0.);
                close(l.p2.y, 30.);
                bends.push((e.common.layer.clone(), l.p1.x));
            }
            EntityType::Text(t) => {
                assert_eq!(e.common.layer, "NOTES");
                assert!(t.location.y < 0.);
                labels += 1;
            }
            _ => panic!("unexpected cut artifact"),
        }
    }
    assert_eq!((cuts, bends.len(), labels), (1, 2, 3));
    assert_eq!(bends[0].0, "BEND_UP");
    assert_eq!(bends[1].0, "BEND_DOWN");
    for (i, (_, x)) in bends.iter().enumerate() {
        close(*x, report["bends"][i]["line_x_mm"].as_f64().unwrap());
    }
}
#[test]
fn rejects_crossing_bends_and_unmapped_machining() {
    let mut part = strip(2.);
    part["features"][0]["legs"] = json!([50, 10, 10, 30]);
    part["features"][0]["bends"] = json!([90, 90, 90]);
    assert!(build_part(&part).is_err());
    let mut drilled = strip(2.);
    drilled["features"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"hole","op":"holes","centers":[[5,5,0]],"diameter":3}));
    assert!(build_part(&drilled).is_ok());
    assert!(flat_pattern(&drilled, "fold").is_err());
}

#[test]
fn punch_on_vertical_leg_unfolds_to_cut_circle() {
    let mut part = strip(2.);
    part["features"][0]["punches"] = json!([{"leg":2,"along":6,"across":14,"diameter":3}]);
    let s = build_part(&part).unwrap();
    assert!(!s.contains(DVec3::new(24., 14., 11.)));
    assert!(s.contains(DVec3::new(24., 17., 11.)));
    let mut bytes = vec![];
    let rpt = write_flat_dxf(&part, "fold", &mut bytes).unwrap();
    close(
        rpt["blank_area_mm2"].as_f64().unwrap(),
        rpt["length_mm"].as_f64().unwrap() * 30. - std::f64::consts::PI * 2.25,
    );
    let d = Drawing::load(&mut bytes.as_slice()).unwrap();
    let circles: Vec<_> = d
        .entities()
        .filter_map(|e| {
            if let EntityType::Circle(c) = &e.specific {
                Some((&e.common.layer, c))
            } else {
                None
            }
        })
        .collect();
    assert_eq!(circles.len(), 1);
    assert_eq!(circles[0].0, "CUT");
    close(circles[0].1.radius, 1.5);
    close(circles[0].1.center.x, 26. + FRAC_PI_2 * 3.7);
    close(circles[0].1.center.y, 14.);
    part["features"][0]["punches"][0]["along"] = json!(0.8);
    assert!(build_part(&part).is_err());
}

#[test]
fn cli_packages_the_revised_manufacturing_blank() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(
        root.join("bracket.json"),
        include_bytes!("../examples/sheet-bracket.json"),
    )
    .unwrap();
    let run = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_cadex"))
            .current_dir(root)
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "command {:?}: {}\n{}",
            args,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let result: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(result["ok"], true);
        result["result"].clone()
    };
    run(&["validate", "bracket.json"]);
    let original = run(&[
        "flat",
        "bracket.json",
        "sensor_bracket",
        "fold",
        "--dxf",
        "first.dxf",
    ]);
    fs::write(
        root.join("revise.json"),
        r#"[{"op":"parameter.set","part":"sensor_bracket","name":"gauge","value":1.5}]"#,
    )
    .unwrap();
    run(&["apply", "bracket.json", "revise.json"]);
    let revised = run(&["flat", "bracket.json", "sensor_bracket", "fold"]);
    close(
        original["pattern"]["length_mm"].as_f64().unwrap() - revised["length_mm"].as_f64().unwrap(),
        FRAC_PI_2 * 0.5 * (0.35 + 0.45),
    );
    run(&["package", "bracket.json", "release"]);
    let reread: Value =
        serde_json::from_slice(&fs::read(root.join("release/flats/sensor_bracket.json")).unwrap())
            .unwrap();
    close(
        revised["length_mm"].as_f64().unwrap(),
        reread["length_mm"].as_f64().unwrap(),
    );
    let sheet = Drawing::load_file(root.join("release/flats/sensor_bracket.dxf")).unwrap();
    assert_eq!(
        sheet
            .entities()
            .filter(|e| matches!(e.specific, EntityType::Circle(_)))
            .count(),
        3
    );
    for file in [
        "models/sensor_bracket.step",
        "sheets/bracket_detail.pdf",
        "sheets/bracket_detail.svg",
        "manifest.json",
    ] {
        assert!(root.join("release").join(file).is_file(), "{file}");
    }
}
