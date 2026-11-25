use cadex::{
    parts::build_part,
    sheet_metal::{flat_pattern, write_flat_dxf},
};
use cadrum::{DVec3, SurfaceKind};
use dxf::{Drawing, entities::EntityType};
use serde_json::{Value, json};
use std::f64::consts::PI;

fn part() -> Value {
    json!({"id":"cover","parameters":{},"features":[{"id":"fold","op":"flanged_tray",
    "web":[80,60],"thickness":2,"corner_relief":3,"inner_radius":3,"k_factor":0.4,
    "origin":[11,-13,5],"flanges":[{"edge":"x_min","leg":16,"angle":90},{"edge":"x_max","leg":12,"angle":-45,"inner_radius":4,"k_factor":0.3},
        {"edge":"y_min","leg":11,"angle":-90},{"edge":"y_max","leg":18,"angle":110}],
    "punches":[{"face":"web","center":[23,25],"diameter":5},{"face":"x_min","center":[12,6],"diameter":3},
        {"face":"x_max","center":[23,7],"slot":[10,3],"along":"u"},{"face":"y_min","center":[27,6],"slot":[6,2],"along":"v"}]}]})
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-5, "{a} vs {b}");
}
fn number(v: &Value, key: &str) -> f64 {
    v[key].as_f64().unwrap()
}

#[test]
fn distinct_bends_rebuild_with_real_inside_and_outside_surfaces_and_exact_blank() {
    let p = part();
    let report = flat_pattern(&p, "fold").unwrap();
    let solid = build_part(&p).unwrap();
    let web = 80. * 60. - 4. * 3. * 3.;
    let punched =
        PI * (2.5_f64.powi(2) + 1.5_f64.powi(2) + 1.5_f64.powi(2) + 1.) + 7. * 3. + 4. * 2.;
    let mut net = web - punched;
    let mut volume = (web - punched) * 2.;
    for (i, (span, r, k, ang, leg)) in [
        (54., 3., 0.4, 90_f64, 16.),
        (54., 4., 0.3, -45., 12.),
        (74., 3., 0.4, -90., 11.),
        (74., 3., 0.4, 110., 18.),
    ]
    .into_iter()
    .enumerate()
    {
        let theta = ang.to_radians().abs();
        let ba = theta * (r + k * 2.);
        let row = &report["bends"][i];
        near(number(row, "bend_allowance_mm"), ba);
        near(number(row, "bend_length_mm"), span);
        near(number(row, "angle_deg"), ang);
        net += span * (leg + ba);
        volume += span * 2. * (leg + theta * (r + 1.));
        for radius in [r, r + 2.] {
            assert!(solid.iter_face().any(|face| {
                face.surface().is_some_and(|s|matches!(s.kind,SurfaceKind::Cylinder{radius:actual}if (actual-radius).abs()<1e-7))
                    && (face.area()-theta*radius*span).abs()<1e-5
            }),"bend {i} radius {radius}");
        }
    }
    near(solid.volume(), volume);
    near(number(&report, "blank_area_mm2"), net);
    // At the completed +90 X-min bend the marked face is on the inside (X=-3).
    let rim = &report["punches"][1];
    let formed: [f64; 3] =
        serde_json::from_value(rim["formed_marked_rim_witness_mm"].clone()).unwrap();
    for (a, b) in formed.into_iter().zip([8., 0.5, 16.]) {
        near(a, b);
    }
    let midpoint = DVec3::new(7., -1., 16.);
    assert!(!solid.contains(midpoint));
    assert!(solid.contains(midpoint + DVec3::Y * 2.));
    near(
        rim["flat_boundary_witness_mm"][0].as_f64().unwrap(),
        -(PI * 3.8 / 2. + 6.),
    );
    near(rim["flat_boundary_witness_mm"][1].as_f64().unwrap(), 13.5);
}

#[test]
fn cad_dxf_reader_recovers_net_area_from_closed_lines_and_true_semicircles() {
    let mut bytes = Vec::new();
    let report = write_flat_dxf(&part(), "fold", &mut bytes).unwrap();
    let doc = Drawing::load(&mut bytes.as_slice()).unwrap();
    let (mut gross, mut losses, mut runs) = (0., 0., Vec::new());
    let mut labels = Vec::new();
    for item in doc.entities() {
        match &item.specific {
            EntityType::LwPolyline(p) => {
                assert!(p.is_closed());
                assert_eq!(item.common.layer, "CUT");
                let mut area = 0.;
                for (a, b) in p.vertices.iter().zip(p.vertices.iter().cycle().skip(1)) {
                    area += 0.5 * (a.x * b.y - b.x * a.y);
                    if a.bulge != 0. {
                        near(a.bulge, 1.);
                        area += PI * (a.x - b.x).hypot(a.y - b.y).powi(2) / 8.;
                    }
                }
                if p.vertices.iter().any(|v| v.bulge != 0.) {
                    losses += area.abs();
                } else {
                    assert_eq!(p.vertices.len(), 12);
                    gross = area.abs();
                }
            }
            EntityType::Circle(c) => {
                assert_eq!(item.common.layer, "CUT");
                losses += PI * c.radius * c.radius;
            }
            EntityType::Line(l) => {
                runs.push((item.common.layer.clone(), [l.p1.x, l.p1.y, l.p2.x, l.p2.y]))
            }
            EntityType::Text(t) if t.value.len() == 2 => labels.push(t.value.clone()),
            EntityType::Text(_) => {}
            _ => panic!("unexpected cut primitive"),
        }
    }
    near(gross - losses, number(&report, "blank_area_mm2"));
    assert_eq!(labels, ["B1", "B2", "B3", "B4"]);
    assert_eq!(runs.len(), 4);
    assert_eq!(runs[0].0, "BEND_UP");
    assert_eq!(runs[1].0, "BEND_DOWN");
    let x = -(PI / 4.) * 3.8;
    for (a, b) in runs[0].1.into_iter().zip([x, 3., x, 57.]) {
        near(a, b);
    }
    let y = -(PI / 4.) * 3.8;
    for (a, b) in runs[2].1.into_iter().zip([3., y, 77., y]) {
        near(a, b);
    }
}

#[test]
fn single_flange_keeps_the_two_remote_corners_and_unmapped_changes_reject() {
    let mut p = part();
    let f = &mut p["features"][0];
    f["flanges"].as_array_mut().unwrap().truncate(1);
    f["punches"] = json!([]);
    let report = flat_pattern(&p, "fold").unwrap();
    assert_eq!(
        report["relieved_web_corners_mm"],
        json!([[0., 0.], [0., 60.]])
    );
    let s = build_part(&p).unwrap();
    assert!(s.contains(DVec3::new(90.5, -12.5, 6.)));
    assert!(!s.contains(DVec3::new(11.5, -12.5, 6.)));
    p["features"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"drill","op":"holes","diameter":3,"centers":[[35,12,5]]}));
    assert!(flat_pattern(&p, "fold").is_err());
    p["features"].as_array_mut().unwrap().truncate(1);
    p["features"][0]["web"] = json!([4, 60]);
    assert!(flat_pattern(&p, "fold").is_ok());
    p["features"][0]["web"] = json!([2, 60]);
    assert!(format!("{:#}", flat_pattern(&p, "fold").unwrap_err()).contains("corner reliefs"));
}

#[test]
fn rejects_corner_piercings_crossed_slots_bad_legs_and_folded_interference() {
    let mut p = part();
    p["features"][0]["punches"] = json!([{"face":"web","center":[3.4,3.4],"diameter":2}]);
    assert!(format!("{:#}", flat_pattern(&p, "fold").unwrap_err()).contains("corner relief"));
    p["features"][0]["punches"] = json!([{"face":"web","slot":[24,3],"along":"u","center":[30,30]},
        {"face":"web","slot":[22,3],"along":"v","center":[36,35]}]);
    assert!(format!("{:#}", flat_pattern(&p, "fold").unwrap_err()).contains("overlaps punch"));
    p["features"][0]["punches"] = json!([]);
    p["features"][0]["flanges"][0]["leg"] = json!(1);
    assert!(format!("{:#}", flat_pattern(&p, "fold").unwrap_err()).contains("one thickness"));
    p["features"][0]["flanges"] =
        json!([{"edge":"x_min","leg":120,"angle":135},{"edge":"x_max","leg":120,"angle":135}]);
    assert!(format!("{:#}", flat_pattern(&p, "fold").unwrap_err()).contains("touch or overlap"));
    p["features"][0]["flanges"] =
        json!([{"edge":"x_min","leg":28,"angle":135},{"edge":"y_min","leg":28,"angle":135}]);
    assert!(format!("{:#}", flat_pattern(&p, "fold").unwrap_err()).contains("touch or overlap"));
}
