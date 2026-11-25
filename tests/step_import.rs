use cadex::project::{self, Model, Project};
use cadrum::DVec3;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path, process::Command};

const AP214: &[u8] = include_bytes!("fixtures/freecad-nested.step");
const AP203: &[u8] = include_bytes!("fixtures/freecad-ap203.step");

#[test]
fn named_step_reimport_preserves_sub_microradian_rotations_and_their_lever_arm() {
    let mut source = project::empty();
    source.parts.push(
        json!({"id":"offset_body","features":[{"id":"stock","op":"box",
        "origin":[1000000,0,0],"size":[10,4,2]}]}),
    );
    source.assemblies.push(json!({"id":"fixture","instances":[
        {"id":"tilted","ref":"offset_body","rotation":{"axis":[0,0,1],"degrees":0}}
    ]}));
    for radians in [8e-9_f64, -8e-9, 8e-14] {
        source.assemblies[0]["instances"][0]["rotation"]["degrees"] = json!(radians.to_degrees());
        let original = Model::build(&source).unwrap();
        let mut bytes = Vec::new();
        cadex::step::write(&original, "fixture", &mut bytes).unwrap();
        let mut recovered = project::empty();
        let info = project::import_step(&mut recovered, "restored", &bytes).unwrap();
        assert_eq!(info["hierarchy"], "preserved", "{info}");
        let axis_angle = &recovered.assemblies[0]["instances"][0]["rotation"];
        let actual = axis_angle["axis"][2].as_f64().unwrap()
            * axis_angle["degrees"].as_f64().unwrap().to_radians();
        assert!(
            (actual - radians).abs() < 1e-17,
            "{axis_angle} vs {radians}"
        );
        let m = Model::build(&recovered).unwrap();
        let center = m.shape("restored").unwrap().0[0].center();
        let expected_y = 1_000_005. * radians.sin() + 2. * radians.cos();
        assert!(
            (center.y - expected_y).abs() < 8e-10,
            "{center:?} vs {expected_y}"
        );
    }
}

fn check_assembly(p: &Project, name: &str) {
    assert_eq!(p.parts.len(), 1);
    assert_eq!(p.assemblies.len(), 2);
    assert_eq!(p.parts[0]["step_product_name"], "Index bar #1");
    let m = Model::build(p).unwrap();
    let bar = p.parts[0]["id"].as_str().unwrap();
    assert_eq!(m.bom(name).unwrap(), json!([{"ref":bar,"quantity":4}]));
    let [lo, hi] = m.shape(bar).unwrap().0[0].bounding_box();
    assert!(lo.distance(DVec3::ZERO) < 1e-5 && hi.distance(DVec3::new(7., 3., 2.)) < 1e-5);
    let centers = BTreeMap::from([
        ("Front/Left", [14.5, 3., 11.5]),
        ("Front/Right", [27.5, 4., 14.5]),
        ("Rear/Left", [-10., 10.5, 6.5]),
        ("Rear/Right", [-11., 13.5, -6.5]),
    ]);
    let leaves = m.leaves(name).unwrap();
    assert_eq!(leaves.len(), centers.len());
    for (occ, placed) in leaves.iter().zip(&m.shape(name).unwrap().0) {
        assert_eq!(occ.reference, bar);
        let expected = DVec3::from_array(centers[occ.path.as_str()]);
        assert!(
            placed.center().distance(expected) < 1e-7,
            "{} at {:?}",
            occ.path,
            placed.center()
        );
    }
}

#[test]
fn freecad_ap203_and_ap214_repeat_one_definition_through_nested_rotated_frames() {
    for master in [AP203, AP214] {
        let mut p = project::empty();
        let result = project::import_step(&mut p, "vendor", master).unwrap();
        assert_eq!(result["hierarchy"], "preserved", "{result}");
        assert_eq!(result["solid_occurrences"], 4);
        assert_eq!(result["fallback_reason"], Value::Null);
        assert_eq!(p.step_assets.len(), 2);
        let root = p.assemblies.iter().find(|a| a["id"] == "vendor").unwrap();
        assert_eq!(root["step_import"]["step_asset"], result["step_asset"]);
        check_assembly(&p, "vendor");
        let saved = serde_json::to_value(&p).unwrap();
        assert!(project::import_step(&mut p, "VENDOR", master).is_err());
        assert_eq!(saved, serde_json::to_value(&p).unwrap());
    }
}

#[test]
fn unsupported_relationship_keeps_four_located_solids_with_an_explicit_reason() {
    // A Part 21 page directive is valid ISO-8859-1 text, which is outside the
    // named importer's Unicode/direct-text label subset.
    let input = std::str::from_utf8(AP214)
        .unwrap()
        .replace("Index bar #1", r"Index bar \S\D");
    let mut p = project::empty();
    let result = project::import_step(&mut p, "fallback", input.as_bytes()).unwrap();
    assert_eq!(result["hierarchy"], "flattened", "{result}");
    assert!(
        result["fallback_reason"]
            .as_str()
            .unwrap()
            .contains("label escape")
    );
    assert_eq!(p.parts.len(), 4);
    assert_eq!(p.step_assets.len(), 1);
    let m = Model::build(&p).unwrap();
    assert_eq!(m.shape("fallback").unwrap().0.len(), 4);
    for expected in [
        [14.5, 3., 11.5],
        [27.5, 4., 14.5],
        [-10., 10.5, 6.5],
        [-11., 13.5, -6.5],
    ] {
        assert!(
            m.shape("fallback")
                .unwrap()
                .0
                .iter()
                .any(|s| s.center().distance(DVec3::from_array(expected)) < 1e-7)
        );
    }
}

#[test]
fn unstructured_multibody_product_retains_both_original_coordinates() {
    let mut p = project::empty();
    let result = project::import_step(
        &mut p,
        "stock",
        include_bytes!("fixtures/freecad-two-solids.step"),
    )
    .unwrap();
    assert_eq!(result["hierarchy"], "flattened", "{result}");
    assert!(
        result["fallback_reason"]
            .as_str()
            .unwrap()
            .contains("assembly relationships")
    );
    assert_eq!(p.step_assets.len(), 1);
    let model = Model::build(&p).unwrap();
    let solids = &model.shape("stock").unwrap().0;
    assert_eq!(solids.len(), 2);
    for center in [[3.5, 1.5, 1.], [20., 3., 7.5]] {
        assert!(
            solids
                .iter()
                .any(|solid| solid.center().distance(DVec3::from_array(center)) < 1e-7)
        );
    }
}

fn inch_master() -> String {
    let inch_unit = "( CONVERSION_BASED_UNIT('INCH',#901) LENGTH_UNIT() NAMED_UNIT(#900) )";
    std::str::from_utf8(AP214).unwrap()
        .replace("( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) )",inch_unit)
        .replace("ENDSEC;\nEND-ISO", "#900=DIMENSIONAL_EXPONENTS(1.,0.,0.,0.,0.,0.,0.);\n#901=LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4),#902);\n#902=(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.));\nENDSEC;\nEND-ISO")
}

#[test]
fn inch_placements_and_escaped_unicode_labels_survive() {
    let input = inch_master().replace("'Front'", r"'Face''s #2,;\X2\03A9\X0\'");
    let mut p = project::empty();
    let result = project::import_step(&mut p, "inch", &input.into_bytes()).unwrap();
    assert_eq!(result["hierarchy"], "preserved", "{result}");
    let m = Model::build(&p).unwrap();
    assert!(
        m.leaves("inch")
            .unwrap()
            .iter()
            .any(|o| o.path == "Face's #2,;Ω/Left")
    );
    for expected in [
        [14.5, 3., 11.5],
        [27.5, 4., 14.5],
        [-10., 10.5, 6.5],
        [-11., 13.5, -6.5],
    ] {
        assert!(
            m.shape("inch")
                .unwrap()
                .0
                .iter()
                .any(|s| s.center().distance(DVec3::from_array(expected) * 25.4) < 1e-6)
        );
    }
}

#[test]
fn concurrent_millimetre_and_inch_transfers_keep_physical_dimensions() {
    let inch = inch_master();
    let start = std::sync::Barrier::new(4);
    std::thread::scope(|scope| {
        for i in 0..4 {
            let master = if i % 2 == 0 { inch.as_bytes() } else { AP214 };
            let unit = if i % 2 == 0 { 25.4 } else { 1.0 };
            let start = &start;
            scope.spawn(move || {
                start.wait();
                for _ in 0..4 {
                    let mut p = project::empty();
                    let result = project::import_step(&mut p, "jig", master).unwrap();
                    assert_eq!(result["hierarchy"], "preserved");
                    let model = Model::build(&p).unwrap();
                    let mut exchanged = Vec::new();
                    cadex::step::write(&model, "jig", &mut exchanged).unwrap();
                    let read = cadex::step::read_solids(exchanged.as_slice()).unwrap();
                    assert_eq!(read.len(), 4);
                    assert!(
                        read.iter()
                            .any(|s| s.center().distance(DVec3::new(14.5, 3., 11.5) * unit) < 1e-6)
                    );
                    for s in &read {
                        cadex::integrity::validate(s).unwrap();
                    }
                }
            });
        }
    });
}

#[test]
fn offset_source_axes_and_reversed_representation_relationships() {
    let original = std::str::from_utf8(AP214).unwrap();
    let reverse = original
        .replace("('','',#63,#36)", "('','',#36,#63)")
        .replace("('','',#11,#37)", "('','',#37,#11)")
        .replace("('','',#11,#41)", "('','',#41,#11)");
    let mut p = project::empty();
    let result = project::import_step(&mut p, "reversed", reverse.as_bytes()).unwrap();
    assert_eq!(result["hierarchy"], "preserved", "{result}");
    check_assembly(&p, "reversed");

    // Use an offset and rotated first frame on the Left usage. Independently
    // reopened in FreeCAD to establish the two changed world-space centers.
    let offset=original.replace("#221 = ITEM_DEFINED_TRANSFORMATION('','',#11,#37)","#221 = ITEM_DEFINED_TRANSFORMATION('','',#900,#37)")
        .replace("('',(#11,#64),#214)","('',(#11,#900,#64),#214)")
        .replace("ENDSEC;\nEND-ISO","#900=AXIS2_PLACEMENT_3D('',#901,#13,#902);\n#901=CARTESIAN_POINT('',(1.,2.,0.));\n#902=DIRECTION('',(0.,1.,0.));\nENDSEC;\nEND-ISO");
    let mut p = project::empty();
    let result = project::import_step(&mut p, "offset", offset.as_bytes()).unwrap();
    assert_eq!(result["hierarchy"], "preserved", "{result}");
    let m = Model::build(&p).unwrap();
    let centers: BTreeMap<_, _> = m
        .leaves("offset")
        .unwrap()
        .iter()
        .zip(&m.shape("offset").unwrap().0)
        .map(|(occ, s)| (occ.path.as_str(), s.center()))
        .collect();
    assert!(centers["Front/Left"].distance(DVec3::new(11.5, 3., 2.5)) < 1e-7);
    assert!(centers["Rear/Left"].distance(DVec3::new(-10., 1.5, 9.5)) < 1e-7);
}

fn cli(dir: &Path, args: &[&str]) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_cadex"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{args:?}: {} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice::<Value>(&output.stdout).unwrap()["result"].clone()
}

#[test]
fn public_cli_roundtrip_keeps_names_and_instance_geometry() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("freecad.step"), AP214).unwrap();
    cli(dir.path(), &["init", "first.json"]);
    let first = cli(
        dir.path(),
        &["import-step", "first.json", "vendor", "freecad.step"],
    );
    assert_eq!(first["imported"]["hierarchy"], "preserved", "{first}");
    fs::remove_file(dir.path().join("freecad.step")).unwrap();
    cli(
        dir.path(),
        &["export", "first.json", "vendor", "exchange.step"],
    );
    cli(dir.path(), &["init", "second.json"]);
    let second = cli(
        dir.path(),
        &["import-step", "second.json", "reimported", "exchange.step"],
    );
    assert_eq!(second["imported"]["hierarchy"], "preserved", "{second}");
    let imported: Project =
        serde_json::from_slice(&fs::read(dir.path().join("second.json")).unwrap()).unwrap();
    check_assembly(&imported, "reimported");
}
