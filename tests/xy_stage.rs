use cadex::project::{Model, Project, apply, resolve_drawing};
use cadrum::SurfaceKind;
use serde_json::{Value, json};

fn stage() -> Project {
    serde_json::from_str(include_str!("../examples/xy-stage.json")).unwrap()
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-5, "measured {a}, expected {b}");
}

fn placement(model: &Model, path: &str) -> [f64; 16] {
    model
        .leaves("xy_stage")
        .unwrap()
        .iter()
        .find(|leaf| leaf.path == path)
        .unwrap()
        .transform
}

/// End rings on an actual machined cylinder, in its definition coordinates.
fn axial_lands(model: &Model, part: &str, diameter: f64) -> Vec<[f64; 2]> {
    model.shape(part).unwrap().0[0]
        .iter_face()
        .filter_map(|face| {
            let surface = face.surface()?;
            let SurfaceKind::Cylinder { radius } = surface.kind else {
                return None;
            };
            if (2. * radius - diameter).abs() > 1e-7 || surface.axis_z.x.abs() < 0.999999 {
                return None;
            }
            let mut rings: Vec<_> = face
                .iter_edge()
                .filter(|edge| edge.start_point().distance(edge.end_point()) < 1e-7)
                .map(|edge| edge.start_point().x)
                .collect();
            rings.sort_by(f64::total_cmp);
            <[f64; 2]>::try_from(rings).ok()
        })
        .collect()
}

fn mounting_holes(model: &Model, part: &str, diameter: f64) -> Vec<(i32, i32)> {
    let mut points: Vec<_> = model.shape(part).unwrap().0[0]
        .iter_face()
        .filter_map(|face| {
            let surface = face.surface()?;
            let SurfaceKind::Cylinder { radius } = surface.kind else {
                return None;
            };
            (surface.axis_z.z.abs() > 0.999999 && (2. * radius - diameter).abs() < 1e-7).then_some(
                (
                    (surface.origin.x * 100.).round() as i32,
                    (surface.origin.y * 100.).round() as i32,
                ),
            )
        })
        .collect();
    points.sort_unstable();
    points
}

#[test]
fn both_strokes_meet_their_corners_with_full_guides_threads_and_fixed_interfaces() {
    let mut design = stage();
    let mut fixed_upper = None;
    for stroke in [60, 110] {
        if stroke == 110 {
            let edit: Value =
                serde_json::from_str(include_str!("../examples/extend-xy-stage.json")).unwrap();
            apply(&mut design, &edit).unwrap();
        }
        for x in [0, stroke] {
            for y in [0, 40] {
                design.parameters.insert("x_position".into(), json!(x));
                design.parameters.insert("y_position".into(), json!(y));
                let model = Model::build(&design).unwrap();
                let leaves = model.leaves("xy_stage").unwrap();
                assert_eq!(leaves.len(), 22);
                assert_eq!(model.clashes("xy_stage").unwrap(), json!([]));
                let order = design
                    .drawings
                    .iter()
                    .find(|s| s["id"] == "order_list")
                    .unwrap();
                let order = resolve_drawing(&design, order).unwrap();
                let (_, prepared) =
                    cadex::assembly_sheet::prepare(&design, &model, &order).unwrap();
                assert_eq!(prepared["balloons"].as_array().unwrap().len(), 3);
                let table = placement(&model, "slide/upper/slide");
                near(table[3], f64::from(30 + x));
                near(table[7], f64::from(y - 20));
                near(table[11] + 34., 68.);
                let lands = axial_lands(&model, "carrier", 6.);
                assert_eq!(lands.len(), 1);
                near(lands[0][0], -6.);
                near(lands[0][1], 6.);
                for (axis, position, range) in [("x", x, stroke), ("y", y, 40)] {
                    let lead = axial_lands(&model, &format!("{axis}_spindle"), 6.)
                        .into_iter()
                        .max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0])))
                        .unwrap();
                    near(lead[0], 12.);
                    near(lead[1], f64::from(range + 47));
                    let center = f64::from(position + 30);
                    let engaged = (lead[1].min(center + lands[0][1])
                        - lead[0].max(center + lands[0][0]))
                    .max(0.);
                    near(engaged, 12.);
                    let guide = axial_lands(&model, &format!("{axis}_rail"), 10.);
                    assert_eq!(guide.len(), 1);
                    let supported = (0.2 + guide[0][1]).min(center + 16.)
                        - (0.2 + guide[0][0]).max(center - 16.);
                    near(supported, 32.);
                }
                assert_eq!(
                    mounting_holes(&model, "x_bed", 4.5),
                    [(1700, -3300), (1700, 3300), (10300, -3300), (10300, 3300)]
                );
                assert_eq!(
                    mounting_holes(&model, "carrier", 4.),
                    [(-1250, -1250), (-1250, 1250), (1250, -1250), (1250, 1250)]
                );
                if x == 0 && y == 0 {
                    let upper = model.shape("y_axis").unwrap();
                    let view = (
                        upper.bounds(),
                        upper.volume(),
                        placement(&model, "slide/upper/bed"),
                    );
                    if let Some(previous) = fixed_upper {
                        assert_eq!(view, previous);
                    }
                    fixed_upper = Some(view);
                    let drawing = design
                        .drawings
                        .iter()
                        .find(|v| v["id"] == "x_spindle_sheet")
                        .unwrap();
                    assert_eq!(
                        resolve_drawing(&design, drawing).unwrap()["number"],
                        format!("PS-103-X{stroke}")
                    );
                    for axis in ["x", "y"] {
                        let certificate = model
                            .check_report(&design, &format!("{axis}_usable_travel"))
                            .unwrap();
                        assert_eq!(certificate["status"], "certified");
                        assert!(certificate["lower_bound_mm"].as_f64().unwrap() >= 1.5);
                    }
                }
            }
        }
    }
}

#[test]
fn quarter_turn_uses_the_right_hand_lead_and_both_drives_have_positive_retention() {
    let mut design = stage();
    design.parameters.insert("x_position".into(), json!(0.25));
    design.parameters.insert("y_position".into(), json!(0.25));
    let model = Model::build(&design).unwrap();
    for spindle in ["spindle", "slide/upper/spindle"] {
        let m = placement(&model, spindle);
        // Each index dimple starts on local +Y. Positive nut motion turns the screw -90 degrees.
        near(m[1], 0.);
        near(m[5], 0.);
        near(m[9], -1.);
    }
    for axis in ["x", "y"] {
        let dots = axial_lands(&model, &format!("{axis}_spindle"), 1.2);
        assert_eq!(dots.len(), 11, "ten divisions and a paired zero mark");
        for span in dots {
            near(span[1] - span[0], 1.);
        }
    }
    let bed = axial_lands(&model, "x_bed", 12.4)[0];
    let flange = axial_lands(&model, "x_spindle", 11.8)[0];
    let washer = axial_lands(&model, "thrust_washer", 12.)[0];
    near(
        (bed[1] - bed[0]) - (flange[1] - flange[0]) - (washer[1] - washer[0]),
        0.15,
    );
    let rail = axial_lands(&model, "x_rail", 10.)[0];
    let rear = axial_lands(&model, "x_bed", 10.02)
        .into_iter()
        .max_by(|a, b| a[1].total_cmp(&b[1]))
        .unwrap();
    near(rear[1] - (rail[1] - rail[0]), 0.2);
    near(rear[1] - rear[0], 6.);
    // During assembly the rear journal must pass through the actual tapped nut.
    // The drawing specifies a 5.0 mm pilot. Leave clearance below the thread minor.
    for axis in ["x", "y"] {
        let journal = axial_lands(&model, &format!("{axis}_spindle"), 4.7)[0];
        let tail_seat = axial_lands(&model, &format!("{axis}_bed"), 4.76)[0];
        near(journal[1] - journal[0], 7.);
        near(tail_seat[1] - journal[1], 1.5);
        near(journal[1] - tail_seat[0], 5.5);
    }
    let bom = model.bom("xy_stage").unwrap();
    for (id, number, qty) in [
        ("screw_m4_12", "SSCF-M4-12-A2", 8),
        ("thrust_washer", "HPW-M6-V1-A2", 2),
    ] {
        let row = bom
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["ref"] == id)
            .unwrap();
        assert_eq!(row["purchase"]["part_number"], number);
        assert_eq!(row["quantity"], qty);
    }
}

#[test]
fn overtravel_short_nut_and_rotated_upper_module_fail_their_own_requirements() {
    let mut travel = stage();
    travel.parameters.insert("x_position".into(), json!(60.1));
    let err = Model::build(&travel).err().unwrap();
    assert!(format!("{err:#}").contains("outside limits"));
    let mut nut = stage();
    nut.parameters.insert("nut_length".into(), json!(6));
    let model = Model::build(&nut).unwrap();
    assert!(model.check_report(&nut, "x_thread_near").is_err());
    let mut tilted = stage();
    let group = tilted
        .assemblies
        .iter_mut()
        .find(|a| a["id"] == "crosshead")
        .unwrap();
    group["instances"][1]["rotation"]["degrees"] = json!(89);
    let model = Model::build(&tilted).unwrap();
    let result = model.check_report(&tilted, "axis_squareness").unwrap();
    assert_eq!(result["status"], "failed");
    near(result["actual"].as_f64().unwrap(), 89.);
}
