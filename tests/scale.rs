use cadex::{
    drawings,
    project::{Model, Project},
};
use cadrum::Solid;
use serde_json::json;
use std::time::Instant;

/// Repeatable larger-assembly benchmark. Run the optimized test with --ignored --nocapture.
#[test]
#[ignore = "extended 1024-occurrence interchange and drawing qualification"]
fn thousand_occurrence_panel() {
    let instances = (0..32)
        .flat_map(|y| {
            (0..32).map(move |x| {
                json!({
                    "id":format!("tile_{x}_{y}"),"ref":"tile","translation":[11*x,11*y,0]
                })
            })
        })
        .collect::<Vec<_>>();
    let project: Project = serde_json::from_value(json!({"format":"cadex/1","units":"mm",
        "parts":[{"id":"tile","features":[{"id":"blank","op":"box","size":[10,10,2]}]}],
        "assemblies":[{"id":"panel","instances":instances}],
        "drawings":[{"id":"plan","ref":"panel","title":"Array layout","overall_dimensions":true}]}))
    .unwrap();
    let t = Instant::now();
    let model = Model::build(&project).unwrap();
    let geometry_time = t.elapsed();
    assert_eq!(model.bom("panel").unwrap()[0]["quantity"], 1024);
    assert_eq!(model.clashes("panel").unwrap().as_array().unwrap().len(), 0);
    let solid = model.shape("panel").unwrap();
    assert!((solid.volume() - 204800.).abs() < 1e-5);
    let t = Instant::now();
    let sheet = drawings::render(solid, &project.drawings[0]).unwrap();
    sheet.validate_formats().unwrap();
    let drawing_time = t.elapsed();
    let path = tempfile::NamedTempFile::new().unwrap();
    let t = Instant::now();
    let mut file = std::fs::File::create(path.path()).unwrap();
    cadex::step::write(&model, "panel", &mut file).unwrap();
    drop(file);
    let size = std::fs::metadata(path.path()).unwrap().len();
    let restored = Solid::read_step(&mut std::fs::File::open(path.path()).unwrap()).unwrap();
    assert_eq!(restored.len(), 1024);
    assert!((restored.iter().map(Solid::volume).sum::<f64>() - 204800.).abs() < 1e-5);
    let mut reopened = cadex::kernel::Shape(restored);
    reopened.0.reverse();
    cadex::step::verify_roundtrip(&model, "panel", &reopened).unwrap();
    println!(
        "build {geometry_time:?}, draw {drawing_time:?}, STEP write+read {:?}, {size} bytes",
        t.elapsed()
    );
}
