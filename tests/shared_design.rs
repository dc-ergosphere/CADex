use cadex::project::{self, Model, Project};
use serde_json::{Value, json};

#[test]
fn configuration_marks_use_local_dimensions_and_preserve_fractional_sizes() {
    let source: Project = serde_json::from_value(json!({
        "format":"cadex/1","units":"mm","parameters":{"size":90},
        "parts":[{"id":"pin","parameters":{"size":1.25},"features":[{"id":"pin","op":"cylinder","diameter":"size","length":8}]}],
        "drawings":[{"id":"pin_sheet","ref":"pin","precision":0,"number":["P-",{"expr":"size"},"-","01"]}]
    })).unwrap();
    let mut sheet = source.drawings[0].clone();
    assert_eq!(
        project::resolve_drawing(&source, &sheet).unwrap()["number"],
        "P-1.25-01"
    );
    sheet["number"] = json!("P-001");
    assert_eq!(
        project::resolve_drawing(&source, &sheet).unwrap()["number"],
        "P-001"
    );
    for malformed in [json!([]), json!(["P-", true]), json!({"typo":1})] {
        sheet["number"] = malformed;
        assert!(
            project::resolve_drawing(&source, &sheet)
                .unwrap_err()
                .to_string()
                .contains("drawing.number")
        );
    }
}

#[test]
fn one_project_dimension_drives_both_parts_the_mate_and_the_sheet() {
    let mut doc:Project=serde_json::from_value(json!({
        "format":"cadex/1","units":"mm","parameters":{"pilot":"shaft_d - clearance","clearance":0.2,"shaft_d":10},
        "parts":[{"id":"shaft","features":[{"id":"stock","op":"cylinder","diameter":"pilot","length":25}]},
          {"id":"housing","parameters":{"span":"shaft_d*3"},"features":[{"id":"blank","op":"box","size":["span","span",10]},
            {"id":"bore","op":"holes","diameter":"shaft_d","centers":[["span/2","span/2",0]]}]}],
        "assemblies":[{"id":"unit","instances":[{"id":"body","ref":"housing"},{"id":"pin","ref":"shaft","translation":[{"expr":"shaft_d*1.5"},{"expr":"shaft_d*1.5"},0]}]}],
        "drawings":[{"id":"detail","ref":"housing","callouts":[{"view":"top","bore_center":[{"expr":"span/2"},{"expr":"span/2"}],"offset_mm":[6,-8]}]}]
    })).unwrap();
    for dia in [10.0_f64, 14.] {
        project::apply(
            &mut doc,
            &json!([{"op":"parameter.set","name":"shaft_d","value":dia}]),
        )
        .unwrap();
        let m = Model::build(&doc).unwrap();
        assert!(m.clashes("unit").unwrap().as_array().unwrap().is_empty());
        let shaft_volume = std::f64::consts::PI * ((dia - 0.2) / 2.).powi(2) * 25.;
        assert!((m.shape("shaft").unwrap().volume() - shaft_volume).abs() < 1e-6);
        let resolved = project::resolve_drawing(&doc, &doc.drawings[0]).unwrap();
        assert_eq!(
            resolved["callouts"][0]["bore_center"],
            json!([dia * 1.5, dia * 1.5])
        );
    }
    doc.parameters
        .insert("clearance".into(), Value::String("pilot".into()));
    assert!(
        Model::build(&doc)
            .err()
            .unwrap()
            .to_string()
            .contains("cycle")
    );
}
