use cadex::project::{Model, Project, apply};
use cadex::{assembly_sheet, drawings::export_drawing};
use serde_json::json;
use std::{f64::consts::PI, fs};

fn fixture() -> Project {
    serde_json::from_str(include_str!("../examples/fixture.json")).unwrap()
}

fn near(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-5,
        "expected {expected}, measured {actual}"
    );
}

#[test]
fn fixture_bom_checks_and_machined_volumes() {
    let p = fixture();
    let model = Model::build(&p).unwrap();
    let results = model.checks(&p).unwrap();
    assert_eq!(results.len(), 7);
    assert_eq!(
        model.bom("inspection_fixture").unwrap(),
        json!([
            {"ref":"check_disc","quantity":1},{"ref":"fixture_base","quantity":1},
            {"ref":"locating_nest","quantity":1},{"ref":"locator_pin","quantity":2}
        ])
    );
    let stock = 100. * 60. * 10.;
    let mounts = 4. * PI * 3.3_f64.powi(2) * 10.;
    let guides = 2. * PI * (3.01_f64.powi(2) * 8. + 5.05_f64.powi(2) * 2.);
    near(
        model.shape("fixture_base").unwrap().volume(),
        stock - mounts - guides,
    );
    let nest_stock = 80. * 40. * 8.;
    let guides = PI * (3.03_f64.powi(2) + 3.2_f64.powi(2)) * 8.;
    let pocket = PI * 12_f64.powi(2) * 4.;
    near(
        model.shape("locating_nest").unwrap().volume(),
        nest_stock - guides - pocket,
    );
}

#[test]
fn revising_base_thickness_moves_nested_disc_and_preserves_pin_seats() {
    let mut p = fixture();
    let original = Model::build(&p).unwrap();
    apply(
        &mut p,
        &json!([{"op":"parameter.set","part":"fixture_base","name":"thickness","value":12}]),
    )
    .unwrap();
    let revised = Model::build(&p).unwrap();
    revised.checks(&p).unwrap();
    let disc_volume = PI * 11.9_f64.powi(2) * 8.;
    let pin_volume = PI * (5_f64.powi(2) * 1.9 + 2.99_f64.powi(2) * 16.);
    for (model, thickness) in [(&original, 10.), (&revised, 12.)] {
        let assembly = model.shape("inspection_fixture").unwrap();
        near(assembly.bounds()[5], thickness + 12.);
        let disc = assembly
            .0
            .iter()
            .find(|s| (s.volume() - disc_volume).abs() < 1e-5)
            .unwrap();
        near(disc.center().z, thickness + 8.);
        near(disc.center().x, 50.);
        near(disc.center().y, 30.);
        let pins: Vec<_> = assembly
            .0
            .iter()
            .filter(|s| (s.volume() - pin_volume).abs() < 1e-5)
            .collect();
        assert_eq!(pins.len(), 2);
        for pin in pins {
            near(pin.bounding_box()[0].z, 0.1);
            near(pin.bounding_box()[1].z, 18.);
        }
    }
}

#[test]
fn oversized_pin_produces_quantified_nested_collisions() {
    let mut p = fixture();
    apply(
        &mut p,
        &json!([{"op":"parameter.set","part":"locator_pin","name":"pin_dia","value":6.2}]),
    )
    .unwrap();
    let model = Model::build(&p).unwrap();
    let hits = model.clashes("inspection_fixture").unwrap();
    let hits = hits.as_array().unwrap();
    // Both pins hit the base guide. Only the left pin hits the nest, which
    // has unequal-diameter locating and relief holes.
    assert_eq!(hits.len(), 3, "{hits:?}");
    let interference = hits
        .iter()
        .find(|hit| hit["first"] == "pin_L" && hit["second"] == "upper/nest")
        .unwrap();
    near(
        interference["volume_mm3"].as_f64().unwrap(),
        PI * (3.1_f64.powi(2) - 3.03_f64.powi(2)) * 8.,
    );
    assert!(
        model
            .checks(&p)
            .unwrap_err()
            .to_string()
            .contains("installed_clearance")
    );
}

#[test]
fn publishes_each_shop_sheet_as_svg_and_pdf() {
    let p = fixture();
    let model = Model::build(&p).unwrap();
    let dir = tempfile::tempdir().unwrap();
    for sheet in &p.drawings {
        let resolved = cadex::project::resolve_drawing(&p, sheet).unwrap();
        let (shape, prepared) = assembly_sheet::prepare(&p, &model, &resolved).unwrap();
        let name = sheet["id"].as_str().unwrap();
        let svg = dir.path().join(format!("{name}.svg"));
        let pdf = dir.path().join(format!("{name}.pdf"));
        for path in [&svg, &pdf] {
            export_drawing(&shape, &prepared, path).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
        let page = fs::read_to_string(svg).unwrap();
        for field in ["title", "number", "material", "tolerance"] {
            assert!(
                page.contains(sheet[field].as_str().unwrap()),
                "{name} missing {field}"
            );
        }
        assert!(page.contains("Third-angle") && page.contains("<polyline"));
        let bytes = fs::read(pdf).unwrap();
        assert!(
            bytes.starts_with(b"%PDF-") && bytes.ends_with(b"%%EOF\n"),
            "{name}"
        );
    }
}
