use cadex::{
    project::{self, Model, Project},
    viewer_dimensions::collect,
};
use serde_json::json;
use std::collections::HashSet;

fn plate() -> Project {
    let mut p = project::empty();
    p.parts.push(json!({"id":"plate","parameters":{"w":20},
        "features":[{"id":"block","op":"box","size":["w",12,6]},
                    {"id":"hole","op":"holes","diameter":4,"centers":[[10,6,0]]}]}));
    let linear = json!({"view":"top","axis":"x","from":[0,0],"to":[{"expr":"w"},12],"at":-3,"tolerance":"±0.10"});
    p.drawings.push(json!({"id":"features","ref":"plate","precision":2,"scale":2,"overall_dimensions":false,
        "section":{"axis":"y","at":6},
        "dimensions":[linear,linear,{"view":"front","axis":"y","from":[0,0],"to":[{"expr":"w"},6],"at":23}],
        "angular_dimensions":[{"view":"top","vertex":[0,0],"a":[{"expr":"w"},0],"b":[0,12],"radius_mm":8}],
        "radial_dimensions":[{"view":"top","center":[10,6],"anchor":[12,6],"offset_mm":[11,-6],"kind":"radius"}],
        "callouts":[{"view":"top","bore_center":[10,6],"fit":"H7","offset_mm":[8,9]}]
    }));
    p
}

fn near(p: [f64; 3], q: [f64; 3]) {
    assert!(
        p.iter().zip(q).all(|(a, b)| (a - b).abs() < 1e-5),
        "{p:?} vs {q:?}"
    );
}

#[test]
fn measured_length_is_the_projected_component_and_matches_the_sheet_label() {
    let mut p = plate();
    let mut m = Model::build(&p).unwrap();
    let dims = collect(&p, &m, "plate").unwrap();
    assert_eq!(
        dims.len(),
        5,
        "duplicate author entries should display once"
    );
    let linear = dims.iter().find(|d| d.label.contains("±")).unwrap();
    assert_eq!(
        (linear.kind, linear.unit, linear.label.as_str()),
        ("linear", "mm", "20.00 ±0.10")
    );
    assert!((linear.value - 20.).abs() < 1e-7);
    assert_eq!(linear.owners, ["plate"]);
    near(linear.plane_normal, [0., 0., 1.]);
    near(linear.anchors[0], [0., 0., 6.]);
    near(linear.anchors[1], [20., 12., 6.]);
    assert!(linear.lines.len() >= 5);
    let section = dims.iter().find(|d| d.plane == "section").unwrap();
    assert_eq!(section.view, "front");
    assert!((section.value - 6.).abs() < 1e-7);
    for point in section
        .anchors
        .iter()
        .chain(section.lines.iter().flatten())
        .chain([&section.label_point])
    {
        assert!((point[1] - 6.).abs() < 1e-7);
    }
    let angle = dims.iter().find(|d| d.kind == "angular").unwrap();
    assert_eq!(angle.unit, "deg");
    assert!(
        (angle.value - 90.).abs() < 1e-7 && angle.anchors.len() == 3 && angle.label == "90.00°"
    );
    let radius = dims.iter().find(|d| d.kind == "radius").unwrap();
    assert_eq!(radius.label, "R2.00");
    near(radius.anchors[0], [10., 6., 6.]);
    let diameter = dims.iter().find(|d| d.kind == "diameter").unwrap();
    assert_eq!(diameter.label, "Ø4.00 H7 THRU");
    assert!((diameter.value - 4.).abs() < 1e-7);
    p.parts[0]["parameters"]["w"] = json!(24);
    m = Model::build(&p).unwrap();
    let dims = collect(&p, &m, "plate").unwrap();
    assert!(dims.iter().any(|d| d.label == "24.00 ±0.10"));
}

#[test]
fn carries_nested_rotations_and_occurrence_visibility_into_every_witness() {
    let mut p = plate();
    p.assemblies = vec![
        json!({"id":"carrier","instances":[
        {"id":"unit","ref":"plate","translation":[2,3,4],"rotation":{"axis":[0,0,1],"degrees":90}}]}),
        json!({"id":"rig","instances":[{"id":"upper","ref":"carrier","translation":[30,40,50],"rotation":{"axis":[1,0,0],"degrees":90}},
                                       {"id":"raw","ref":"plate","translation":[90,0,0]}]}),
    ];
    p.drawings.push(
        json!({"id":"carrier_sheet","ref":"carrier","scale":2,"overall_dimensions":false,
        "dimensions":[{"view":"top","axis":"y","from":[2,3],"to":[-10,23],"at":6}]}),
    );
    let m = Model::build(&p).unwrap();
    let dims = collect(&p, &m, "rig").unwrap();
    assert_eq!(dims.len(), 11);
    let item = dims
        .iter()
        .find(|d| d.occurrence == "upper/unit" && d.label.contains("±"))
        .unwrap();
    near(item.anchors[0], [32., 30., 53.]);
    near(item.anchors[1], [20., 30., 73.]);
    near(item.plane_normal, [0., -1., 0.]);
    assert_eq!(item.owners, ["upper/unit"]);
    assert!(
        item.lines
            .iter()
            .flatten()
            .all(|p| (p[1] - 30.).abs() < 1e-5)
    );
    let assembly = dims.iter().find(|d| d.drawing == "carrier_sheet").unwrap();
    assert_eq!(assembly.occurrence, "upper");
    assert_eq!(assembly.owners, ["upper/unit"]);
    let solo = collect(&p, &m, "carrier").unwrap();
    let carrier = solo.iter().find(|d| d.subject == "carrier").unwrap();
    assert!(carrier.occurrence.is_empty());
    assert_eq!(carrier.owners, ["unit"]);
    let raw = dims
        .iter()
        .find(|d| d.occurrence == "raw" && d.label.contains("±"))
        .unwrap();
    near(raw.anchors[0], [90., 0., 6.]);
    near(raw.plane_normal, [0., 0., 1.]);
    assert_eq!(
        dims.iter().map(|d| &d.id).collect::<HashSet<_>>().len(),
        dims.len()
    );
}

#[test]
fn excludes_exploded_installation_witnesses_and_plain_text_and_rejects_detached_anchors() {
    let mut p = plate();
    p.drawings.clear();
    p.assemblies.push(json!({"id":"pair","instances":[{"id":"one","ref":"plate"},{"id":"two","ref":"plate","translation":[40,0,0]}]}));
    p.drawings.push(
        json!({"id":"explosion","ref":"pair","exploded":{"two":[10,0,0]},
        "dimensions":[{"from":[0,0],"to":[70,12],"axis":"x","at":-3}]}),
    );
    p.drawings.push(json!({"id":"plain","ref":"plate","callouts":[{"anchor":[0,0],"text":"Hand finish edge","offset_mm":[12,8]}]}));
    let m = Model::build(&p).unwrap();
    assert!(collect(&p, &m, "pair").unwrap().is_empty());
    p.drawings.push(json!({"id":"bad","ref":"plate","dimensions":[{"from":[99,101],"to":[20,12],"axis":"x","at":-3}]}));
    assert!(
        format!(
            "{:#}",
            collect(&p, &m, "plate")
                .err()
                .expect("detached witness accepted")
        )
        .contains("misses projected geometry")
    );
}

#[test]
fn independent_detail_scale_preserves_the_model_diameter() {
    let mut p = plate();
    p.drawings = vec![
        json!({"id":"inset","ref":"plate","scale":1,"precision":3,"overall_dimensions":false,
        "detail":{"source":"top","center":[10,6],"size":[8,8],"scale":4},
        "radial_dimensions":[{"view":"detail","center":[10,6],"anchor":[12,6],"kind":"diameter","offset_mm":[5,-6],"tolerance":"±0.02"}]}),
    ];
    let m = Model::build(&p).unwrap();
    let dims = collect(&p, &m, "plate").unwrap();
    assert_eq!(dims.len(), 1);
    let d = &dims[0];
    assert_eq!(
        (d.view, d.projection, d.plane),
        ("detail", "top", "projection")
    );
    assert_eq!(d.label, "Ø4.000 ±0.02");
    assert!((d.value - 4.).abs() < 1e-7);
    near(d.anchors[0], [10., 6., 6.]);
    near(d.anchors[1], [12., 6., 6.]);
}

#[test]
fn mixed_sheets_keep_valid_annotations_and_report_a_bad_definition_once() {
    let mut p = plate();
    p.drawings.insert(
        0,
        json!({"id":"unresolved","ref":"plate","dimensions":[
            {"from":[{"expr":"undefined_parameter"},0],"to":[20,12],"at":15}
        ]}),
    );
    p.assemblies
        .push(json!({"id":"pair","instances":[{"id":"left","ref":"plate"},
        {"id":"right","ref":"plate","translation":[25,0,0]}]}));
    let m = Model::build(&p).unwrap();
    let report = cadex::viewer_dimensions::report(&p, &m, "pair").unwrap();
    assert_eq!(report.dimensions.len(), 10);
    assert!(report.dimensions.iter().all(|d| d.drawing == "features"));
    assert_eq!(report.dimension_warnings.len(), 1);
    let w = &report.dimension_warnings[0];
    assert_eq!(
        (w.drawing.as_str(), w.subject.as_str()),
        ("unresolved", "plate")
    );
    assert!(w.message.contains("undefined_parameter"), "{}", w.message);
    assert!(project::resolve_drawing(&p, &p.drawings[0]).is_err());
}
