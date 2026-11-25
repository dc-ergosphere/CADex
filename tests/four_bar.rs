use cadex::{
    parts,
    project::{Model, Project},
};
use cadrum::{DVec2, SurfaceKind};
use serde_json::json;

#[test]
fn degree_functions_preserve_parameter_names_and_reject_domain_errors() {
    let p = json!({"sin":3.,"min":2,"angle":30.});
    for (expr, expected) in [
        ("sin + sin(angle)", 3.5),
        ("cos(180)", -1.),
        ("tan(-45)", -1.),
        ("asin(0.5)", 30.),
        ("acos(-1)", 180.),
        ("atan(1)", 45.),
        ("atan2(2,-2)", 135.),
        ("max(min,abs(-4),sqrt(9))+min(3,2,1)", 5.),
    ] {
        assert!(
            (parts::value(&json!(expr), &p).unwrap() - expected).abs() < 1e-10,
            "{expr}"
        );
    }
    for expr in [
        "atan2(0,0)",
        "asin(1.1)",
        "acos(-1.001)",
        "tan(-270)",
        "sqrt(-1)",
        "min(1)",
        "sin(1,2)",
        "max(2,)",
        "f(3)",
    ] {
        assert!(parts::value(&json!(expr), &p).is_err(), "{expr}");
    }
}

fn pivots(model: &Model, link: &str, radius: f64) -> Vec<DVec2> {
    let occurrence = model
        .leaves("four_bar")
        .unwrap()
        .iter()
        .find(|o| o.path == link)
        .unwrap();
    let shape = model
        .shape(&occurrence.reference)
        .unwrap()
        .transformed(occurrence.transform)
        .unwrap();
    shape.0[0]
        .iter_face()
        .filter_map(|face| face.surface())
        .filter_map(|surface| {
            if let SurfaceKind::Cylinder { radius: r } = surface.kind
                && (r - radius).abs() < 1e-7
            {
                Some(DVec2::new(surface.origin.x, surface.origin.y))
            } else {
                None
            }
        })
        .collect()
}

#[test]
fn assembled_bores_close_at_measured_pin_axes_over_the_input_stroke() {
    let mut p: Project = serde_json::from_str(include_str!("../examples/four-bar.json")).unwrap();
    for degrees in [0., 15., 25., 60., 90., 120.] {
        p.assemblies[0]["parameters"]["crank_angle"] = json!(degrees);
        let model = Model::build(&p).unwrap();
        model.checks(&p).unwrap();
        let b = pivots(&model, "crank", 2.)[0];
        let c = pivots(&model, "rocker", 2.)[0];
        let holes = pivots(&model, "coupler", 2.05);
        assert_eq!(holes.len(), 2);
        for axis in [b, c] {
            assert!(
                holes
                    .iter()
                    .map(|hole| hole.distance(axis))
                    .fold(f64::INFINITY, f64::min)
                    < 1e-8
            );
        }
        // Independent cosine-law solution about the grounded rocker pivot.
        let input = DVec2::from_angle(f64::to_radians(degrees)) * 18.;
        let right = DVec2::new(60., 0.);
        let baseline = input - right;
        let length = baseline.length();
        let angle = baseline.y.atan2(baseline.x)
            - ((length * length + 32. * 32. - 40. * 40.) / (2. * length * 32.)).acos();
        let rocker_tip = right + DVec2::from_angle(angle) * 32.;
        assert!(b.distance(input) < 1e-8 && c.distance(rocker_tip) < 1e-8);
    }
    p.assemblies[0]["parameters"]["crank_angle"] = json!(170);
    let why = match Model::build(&p) {
        Ok(_) => panic!("unreachable pose built successfully"),
        Err(error) => error,
    };
    assert!(format!("{why:#}").contains("sqrt needs a nonnegative argument"));
    let sweep = cadex::motion::sweep(&p, "four_bar", "crank_angle", 0., 170., 17).unwrap_err();
    assert!(format!("{sweep:#}").contains("Sweep sample 13"));
}
