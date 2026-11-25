use cadex::project::{Model, Project, apply};
use cadrum::{DVec3, Solid, SurfaceKind};
use serde_json::{Value, json};
use std::f64::consts::PI;

fn project(parts: Value) -> Project {
    serde_json::from_value(json!({"format":"cadex/1","units":"mm","parts":parts})).unwrap()
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} != {b}")
}
fn error(p: &Project) -> String {
    match Model::build(p) {
        Ok(_) => panic!("Dependency error expected"),
        Err(e) => format!("{e:#}"),
    }
}

#[test]
fn tool_change_rebuilds_rotated_derived_part_in_declaration_independent_order() {
    let mut p = project(json!([
        {"id":"carrier","parameters":{"x":25},"source":{"ref":"stock","rotation":{"axis":[0,0,1],"degrees":90},"translation":[30,0,0]},
         "features":[{"id":"port","op":"linked_solid","ref":"drill","mode":"cut","translation":["x",6,-2]}]},
        {"id":"second","source":{"ref":"carrier","translation":[100,0,0]}},
        {"id":"drill","parameters":{"diameter":3},"features":[{"id":"bit","op":"cylinder","diameter":"diameter","length":8}]},
        {"id":"stock","features":[{"id":"blank","op":"box","size":[12,10,4]}]}
    ]));
    for diameter in [3, 4] {
        apply(
            &mut p,
            &json!([{"op":"parameter.set","part":"drill","name":"diameter","value":diameter}]),
        )
        .unwrap();
        let m = Model::build(&p).unwrap();
        close(m.shape("stock").unwrap().volume(), 480.);
        for (id, shift) in [("carrier", 0.), ("second", 100.)] {
            let shape = m.shape(id).unwrap();
            close(shape.volume(), 480. - PI * (diameter as f64).powi(2));
            let bound = shape.bounds();
            close(bound[0], 20. + shift);
            close(bound[1], 0.);
            close(bound[3], 30. + shift);
            close(bound[4], 12.);
            let cylinder = shape.0[0]
                .iter_face()
                .filter_map(|f| f.surface())
                .find(|s| matches!(s.kind, SurfaceKind::Cylinder { .. }))
                .unwrap();
            close(cylinder.origin.x, 25. + shift);
            close(cylinder.origin.y, 6.);
        }
    }
}

#[test]
fn linked_union_intersection_and_placed_feature_pattern() {
    let p = project(json!([
        {"id":"bar","source":{"ref":"tile"},"features":[
           {"id":"join","op":"linked_solid","ref":"tile","translation":[8,0,0]},
           {"id":"copies","op":"linear_pattern","source":"join","count":2,"step":[8,0,0]},
           {"id":"keep","op":"linked_solid","ref":"useful","mode":"intersect","translation":[2,0,0]}]},
        {"id":"tile","features":[{"id":"block","op":"box","size":[10,5,3]}]},
        {"id":"useful","features":[{"id":"range","op":"box","size":[20,10,10]}]}
    ]));
    let m = Model::build(&p).unwrap();
    close(m.shape("bar").unwrap().volume(), 20. * 5. * 3.);
    assert_eq!(m.shape("bar").unwrap().0.len(), 1);
    close(m.shape("bar").unwrap().bounds()[0], 2.);
}

#[test]
fn dependencies_reject_missing_cycle_ambiguous_or_disconnected_inputs() {
    assert!(
        error(&project(json!([{"id":"cup","source":{"ref":"lost"}}])))
            .contains("missing part lost")
    );
    let p = project(
        json!([{"id":"a","source":{"ref":"b"}},{"id":"b","features":[{"op":"linked_solid","id":"back","ref":"a"}]}]),
    );
    assert!(error(&p).contains("Cycle in part dependencies"));
    let ambiguous =
        project(json!([{"id":"part","source":{"ref":"a","step_asset":"abc","solid_index":0}}]));
    assert!(error(&ambiguous).contains("unexpected part source field"));
    let detached = project(json!([
        {"id":"a","features":[{"id":"block","op":"box","size":[2,2,2]}]},
        {"id":"b","source":{"ref":"a"},"features":[{"id":"floating","op":"linked_solid","ref":"a","translation":[9,0,0]}]}
    ]));
    assert!(error(&detached).contains("b.floating"));
}

#[test]
fn derived_component_uses_embedded_import_and_preserves_source() {
    let mut p = project(json!([]));
    let mut bytes = Vec::new();
    Solid::write_step(
        [&Solid::cube(DVec3::ZERO, DVec3::new(8., 4., 2.))],
        &mut bytes,
    )
    .unwrap();
    cadex::project::import_step(&mut p, "master", &bytes).unwrap();
    p.parts.insert(0,json!({"id":"machined","source":{"ref":"master"},"features":[{"id":"bore","op":"holes","diameter":2,"centers":[[4,2,0]]}]}));
    let m = Model::build(&p).unwrap();
    assert_eq!(p.step_assets.len(), 1);
    close(m.shape("master").unwrap().volume(), 64.);
    close(m.shape("machined").unwrap().volume(), 64. - PI * 2.);
}
