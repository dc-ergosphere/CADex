use cadex::{
    assembly_sheet, fabrication,
    project::{Model, Project, apply, resolve_drawing},
};
use serde_json::{Value, json};

fn project() -> Project {
    serde_json::from_str(include_str!("../examples/conveyor.json")).unwrap()
}

fn near(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-5,
        "expected {expected}, measured {actual}"
    );
}

fn row<'a>(rows: &'a Value, part: &str) -> &'a Value {
    rows.as_array()
        .unwrap()
        .iter()
        .find(|r| r["ref"] == part)
        .unwrap()
}

#[test]
fn width_revision_rebuilds_stock_marks_and_placements_while_the_drive_stays_fixed() {
    let mut design = project();
    let mut installed_motor = None;
    for width in [100, 150] {
        apply(
            &mut design,
            &json!([{"op":"parameter.set","name":"belt_width","value":width}]),
        )
        .unwrap();
        let model = Model::build(&design).unwrap();
        let face = f64::from(width + 20);
        let leaves = model.leaves("conveyor").unwrap();
        assert_eq!(leaves.len(), 63);
        let motor: Vec<_> = leaves
            .iter()
            .filter(|l| l.path.starts_with("mechanism/power_unit/"))
            .map(|l| (l.path.clone(), l.transform))
            .collect();
        assert_eq!(motor.len(), 17);
        if let Some(base) = &installed_motor {
            assert_eq!(&motor, base);
        } else {
            installed_motor = Some(motor);
        }
        let bom = model.bom("conveyor").unwrap();
        assert_eq!(row(&bom, "motor_gearbox")["quantity"], 1);
        assert_eq!(
            row(&bom, "motor_gearbox")["purchase"]["part_number"],
            "4743"
        );
        assert_eq!(row(&bom, "bearing_6001")["quantity"], 4);
        assert_eq!(
            row(&bom, "bearing_6001")["purchase"]["part_number"],
            "6001-2RSH"
        );
        for (station, x) in [("drive", 0.), ("takeup", 300.)] {
            for (side, y) in [("L", -13.), ("R", face + 5.)] {
                let path = format!("mechanism/{station}/bearing_{side}");
                let t = leaves
                    .iter()
                    .find(|leaf| leaf.path == path)
                    .unwrap()
                    .transform;
                for (actual, expected) in [(t[3], x), (t[7], y), (t[11], 49.)] {
                    near(actual, expected);
                }
            }
        }
        let sleeve = model.shape("roller_sleeve").unwrap().bounds();
        near(sleeve[5] - sleeve[2], face);
        let tray = model.shape("return_tray").unwrap().bounds();
        near(tray[4] - tray[1], face + 2.);
        let belt = model.shape("endless_belt").unwrap();
        near(belt.bounds()[4] - belt.bounds()[1], f64::from(width));
        let cuts = fabrication::cut_list(&design, &model, "welded_base").unwrap();
        let tie_mark = format!("CV-302-W{width}");
        assert_eq!(row(&cuts, "cross_tie")["mark"], tie_mark);
        assert_eq!(row(&cuts, "side_rail")["mark"], "CV-301");
        near(
            row(&cuts, "cross_tie")["stock_length_mm"].as_f64().unwrap(),
            face + 4.,
        );
        let drawing = |id| {
            resolve_drawing(
                &design,
                design.drawings.iter().find(|s| s["id"] == id).unwrap(),
            )
            .unwrap()
        };
        assert_eq!(drawing("cross_tie_sheet")["number"], tie_mark);
        let installation = drawing("conveyor_sheet");
        for (index, detail) in [
            (0, "drive_unit_sheet"),
            (0, "tail_unit_sheet"),
            (1, "frame_sheet"),
            (1, "motor_install_sheet"),
            (1, "tray_assembly_sheet"),
            (1, "belt_sheet"),
        ] {
            let mark = drawing(detail)["number"].as_str().unwrap().to_owned();
            assert!(
                installation["notes"][index]
                    .as_str()
                    .unwrap()
                    .contains(&mark)
            );
        }
        assert_eq!(
            drawing("drive_unit_sheet")["tolerance"],
            format!("Assembly per CV-100-W{width}")
        );
        let (_, frame) = assembly_sheet::prepare(&design, &model, &drawing("frame_sheet")).unwrap();
        assert_eq!(row(&frame["parts_list"], "cross_tie")["number"], tie_mark);
        let distance = model.check_report(&design, "roller_spacing").unwrap();
        near(distance["actual"].as_f64().unwrap(), 300.);
        let travel = model.check_report(&design, "takeup_slot_RA").unwrap();
        assert_eq!(travel["status"], "certified");
        assert_eq!(travel["range_mm"], json!([0., 8.]));
        assert!(travel["lower_bound_mm"].as_f64().unwrap() >= 0.3);
    }
}

#[test]
fn a_shortened_tray_setback_or_reduced_take_up_range_breaks_the_intended_checks() {
    let mut design = project();
    design.parameters.insert("tray_setback".into(), json!(35));
    let model = Model::build(&design).unwrap();
    let clashes = model.clashes("conveyor").unwrap();
    let pairs = clashes.as_array().unwrap();
    assert!(
        pairs.iter().any(|c| {
            let paths = [c["first"].as_str(), c["second"].as_str()];
            paths.contains(&Some("mechanism/tray/sheet")) && c["volume_mm3"].as_f64().unwrap() > 3.
        }),
        "{clashes}"
    );
    assert_eq!(
        model.check_report(&design, "no_nominal_overlap").unwrap()["status"],
        "failed"
    );
    design.parameters.insert("slot_travel".into(), json!(6));
    let model = Model::build(&design).unwrap();
    let error = model.check_report(&design, "takeup_slot_LA").unwrap_err();
    assert!(
        format!("{error:#}").contains("outside joint limits"),
        "{error:#}"
    );
}
