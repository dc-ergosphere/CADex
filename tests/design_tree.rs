use cadex::{
    design_tree::{catalog, tree},
    project::{self, Model, Project},
};
use serde_json::{Value, json};

fn example_project() -> Project {
    serde_json::from_value(json!({
        "format":"cadex/1", "units":"mm", "parameters":{"length":20},
        "parts":[
            {"id":"finished","source":{"ref":"blank"},"features":[
                {"id":"machined","op":"linked_solid","ref":"cutter","mode":"cut"}
            ]},
            {"id":"blank","parameters":{"width":"length/2"},
             "datums":{"end":{"origin":["length","width",0]}},
             "features":[{"id":"stock","op":"box","size":["length","width",4]}]},
            {"id":"cutter","features":[{"id":"tool","op":"cylinder","diameter":3,"length":4,"origin":[5,5,0]}]},
            {"id":"spare","features":[{"id":"stock","op":"box","size":[3,3,2]}]}
        ],
        "assemblies":[
            {"id":"line","instances":[{"id":"left","ref":"station"},{"id":"right","ref":"station","translation":[40,0,0]}]},
            {"id":"station","instances":[{"id":"fixture","ref":"finished","translation":[0,3,0]}]}
        ],
        "drawings":[{"id":"stock_sheet","ref":"blank"},{"id":"final_sheet","ref":"finished"},
                    {"id":"install_sheet","ref":"line"},{"id":"spare_sheet","ref":"spare"}],
        "checks":[{"id":"stock_len","ref":"blank","metric":"x_mm","expected":20,"tolerance":0.001},
                  {"id":"pair","ref":"line","metric":"solids","expected":2},
                  {"id":"loose","ref":"spare","metric":"solids","expected":1}]
    })).unwrap()
}

#[test]
fn traces_definition_and_physical_occurrence_dependencies() {
    let mut p = example_project();
    let m = Model::build(&p).unwrap();
    m.checks(&p).unwrap();
    let full = tree(&p, &m, None).unwrap();
    assert_eq!(full["roots"], json!(["line", "spare"]));
    let objects = &full["objects"];
    assert_eq!(objects["finished"]["source"]["ref"], "blank");
    assert_eq!(
        objects["finished"]["dependencies"],
        json!(["blank", "cutter"])
    );
    assert_eq!(objects["finished"]["features"][0]["source_part"], "cutter");
    assert_eq!(
        objects["cutter"]["impact"]["objects"],
        json!(["finished", "line", "station"])
    );
    assert_eq!(objects["blank"]["used_by"], json!(["finished"]));
    assert_eq!(
        objects["blank"]["impact"]["checks"],
        json!(["pair", "stock_len"])
    );
    assert_eq!(
        objects["blank"]["impact"]["drawings"],
        json!(["final_sheet", "install_sheet", "stock_sheet"])
    );
    assert_eq!(objects["blank"]["parameters"]["width"], 10.);
    assert_eq!(objects["blank"]["datums"]["end"]["origin"][0], 20.);
    let root = &objects["line"];
    assert_eq!(root["occurrence_count"], 4);
    assert_eq!(root["leaf_count"], 2);
    assert_eq!(root["bom"], json!([{"ref":"finished","quantity":2}]));
    assert_eq!(root["occurrences"][2]["path"], "right");
    assert_eq!(root["occurrences"][2]["kind"], "assembly");
    let item = &root["occurrences"][3];
    assert_eq!(item["path"], "right/fixture");
    assert_eq!(item["world_transform"][3], 40.);
    assert_eq!(item["world_transform"][7], 3.);
    assert!(tree(&p, &m, Some("bogus")).is_err());

    project::apply(
        &mut p,
        &json!([{"op":"parameter.set","name":"length","value":30}]),
    )
    .unwrap();
    let m = Model::build(&p).unwrap();
    let revised = tree(&p, &m, Some("blank")).unwrap();
    assert_eq!(revised["objects"].as_object().unwrap().len(), 1);
    assert_eq!(revised["parameters"]["length"], 30.);
    let blank = &revised["objects"]["blank"];
    assert_eq!(blank["parameters"]["width"], 15.);
    assert_eq!(blank["parameter_definitions"]["width"], "length/2");
    assert_eq!(blank["datums"]["end"]["origin"], json!([30., 15., 0.]));
    assert!(m.checks(&p).unwrap_err().to_string().contains("stock_len"));
}

#[test]
fn traces_shop_mark_citations_across_independent_parts_without_recursive_notes() {
    let mut doc = example_project();
    doc.drawings[3]["notes"] = json!([["Follow ", {"drawing_number":"stock_sheet"}]]);
    doc.drawings[3]["tolerance"] = json!(["Fit per ", {"drawing_number":"stock_sheet"}]);
    doc.drawings[0]["callouts"] = json!([{"text":["See ",{"drawing_number":"spare_sheet"}]}]);
    let model = Model::build(&doc).unwrap();
    let report = tree(&doc, &model, None).unwrap();
    assert_eq!(
        report["drawing_number_used_by"]["stock_sheet"],
        json!(["spare_sheet"])
    );
    assert_eq!(
        report["objects"]["blank"]["impact"]["drawings"],
        json!(["final_sheet", "install_sheet", "spare_sheet", "stock_sheet"])
    );
    assert_eq!(
        report["objects"]["spare"]["impact"]["drawings"],
        json!(["spare_sheet", "stock_sheet"])
    );
}

#[test]
fn imports_report_content_address_and_native_solid_index_without_embedding_bytes() {
    for (master, count, leaf_count, hierarchy) in [
        (
            include_bytes!("fixtures/freecad-nested.step").as_slice(),
            1,
            4,
            "preserved",
        ),
        (
            include_bytes!("fixtures/freecad-two-solids.step").as_slice(),
            2,
            2,
            "flattened",
        ),
    ] {
        let mut p = project::empty();
        let imported = project::import_step(&mut p, "purchased", master).unwrap();
        let m = Model::build(&p).unwrap();
        let reported = tree(&p, &m, None).unwrap();
        assert_eq!(p.parts.len(), count);
        for part in &p.parts {
            let row = &reported["objects"][part["id"].as_str().unwrap()];
            assert_eq!(row["source"], part["source"]);
            assert_eq!(row["step_product_name"], part["step_product_name"]);
            assert!(
                row["impact"]["objects"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("purchased"))
            );
        }
        let root = &reported["objects"]["purchased"];
        assert_eq!(root["step_import"]["step_asset"], imported["step_asset"]);
        assert_eq!(root["step_import"]["hierarchy"], hierarchy);
        assert_eq!(root["leaf_count"], leaf_count);
        let serialized = reported.to_string();
        assert!(
            p.step_assets
                .values()
                .all(|bytes| !serialized.contains(bytes))
        );
    }
}

#[test]
fn all_published_edit_examples_apply_and_rebuild_from_the_advertised_project() {
    let catalog = catalog();
    for (op, entry) in catalog["edits"].as_object().unwrap() {
        let mut p: Project = serde_json::from_value(catalog["example_project"].clone()).unwrap();
        let cmd = &entry["example"];
        assert_eq!(cmd["op"], op.as_str());
        assert_advertised_fields(entry, cmd);
        project::apply(&mut p, &json!([cmd])).unwrap_or_else(|e| panic!("{op} edit: {e:#}"));
        Model::build(&p).unwrap_or_else(|e| panic!("{op} build: {e:#}"));
    }
}

fn assert_advertised_fields(entry: &Value, example: &Value) {
    for input in example.as_object().unwrap().keys() {
        assert!(
            entry["inputs"].as_array().unwrap().contains(&json!(input)),
            "missing field {input}"
        );
    }
}

#[test]
fn all_published_feature_examples_build_with_their_declared_supporting_geometry() {
    let catalog = catalog();
    for (op, entry) in catalog["features"].as_object().unwrap() {
        let mut p: Project = serde_json::from_value(catalog["example_project"].clone()).unwrap();
        let feature = &entry["example"];
        assert_eq!(feature["op"], op.as_str());
        assert_advertised_fields(entry, feature);
        let mut features = catalog["feature_contexts"][entry["context"].as_str().unwrap()]
            .as_array()
            .unwrap()
            .clone();
        features.push(feature.clone());
        p.parts.push(json!({"id":"sample","features":features}));
        let m = Model::build(&p).unwrap_or_else(|e| panic!("{op} feature: {e:#}"));
        let report = tree(&p, &m, Some("sample")).unwrap();
        let history = &report["objects"]["sample"]["features"];
        let last = history.as_array().unwrap().last().unwrap();
        assert_eq!(last["order"], features.len());
        assert_eq!(last["id"], feature["id"]);
        if features.len() > 1 {
            assert_eq!(last["previous_feature"], features[features.len() - 2]["id"]);
        }
        if let Some(source) = feature.get("source") {
            assert_eq!(&last["source_feature"], source);
        }
    }
}

#[test]
fn cli_exposes_catalog_and_inspects_a_selected_fixture_definition() {
    let cli = env!("CARGO_BIN_EXE_cadex");
    let run = |args: &[&str]| {
        let output = std::process::Command::new(cli).args(args).output().unwrap();
        let response: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(response["ok"], output.status.success(), "{response}");
        response
    };
    let operations = run(&["catalog"]);
    assert_eq!(operations["result"], catalog());
    let report = run(&["tree", "examples/fixture.json", "check_disc"]);
    let objects = &report["result"]["objects"];
    assert_eq!(objects.as_object().unwrap().len(), 1);
    assert_eq!(
        objects["check_disc"]["impact"]["drawings"],
        json!(["disc_sheet", "installation_sheet"])
    );
    let invalid = run(&["tree", "examples/fixture.json", "missing"]);
    assert_eq!(invalid["ok"], false);
    assert!(
        invalid["error"]
            .as_str()
            .unwrap()
            .contains("Unknown object missing")
    );
}
