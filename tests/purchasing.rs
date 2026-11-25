use cadex::project::{Model, Project};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, path::Path, process::Command};

fn cli(dir: &Path, args: &[&str], success: bool) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_cadex"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output.status.success(), success, "{args:?}: {report}");
    report[if success { "result" } else { "error" }].clone()
}

fn project() -> Value {
    json!({
        "format":"cadex/1", "units":"mm",
        "parts":[
            {"id":"rail","purchase":{"manufacturer":"Maker, Inc.","part_number":"R-12",
              "description":"Rail,\n\"sealed\"","source_url":"https://catalog.example/rail?size=12#drawing"},
             "features":[{"id":"shape","op":"tube_member","width":12,"height":8,"wall":1,"length":30}]},
            {"id":"pad","features":[{"id":"stock","op":"box","size":[30,10,2]}]}
        ],
        "assemblies":[
            {"id":"carriage","instances":[{"id":"left","ref":"rail"},
              {"id":"right","ref":"rail","translation":[0,20,0]},
              {"id":"seat","ref":"pad","translation":[0,0,-2]}]},
            {"id":"line","instances":[{"id":"first","ref":"carriage"},
              {"id":"second","ref":"carriage","translation":[50,0,0]}]}
        ],
        "drawings":[{"id":"line_install","ref":"line","parts_list":true,"overall_dimensions":false},
                    {"id":"pad_shop","ref":"pad","number":"M-1","title":"Carriage pad"}]
    })
}

fn save(dir: &Path, project: &Value) {
    fs::write(
        dir.join("design.json"),
        serde_json::to_vec_pretty(project).unwrap(),
    )
    .unwrap();
}

#[test]
fn cli_packages_nested_purchased_parts_without_component_drawings() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let p = project();
    save(dir, &p);
    let purchase = &p["parts"][0]["purchase"];
    let catalog = cli(dir, &["catalog"], true);
    assert_eq!(
        catalog["part_metadata"]["purchase"]["required"],
        json!(["manufacturer", "part_number", "description"])
    );
    let expected =
        json!([{"ref":"pad","quantity":2},{"ref":"rail","quantity":4,"purchase":purchase}]);
    assert_eq!(cli(dir, &["bom", "design.json", "line"], true), expected);
    let tree = cli(dir, &["tree", "design.json"], true);
    assert_eq!(tree["objects"]["rail"]["purchase"], *purchase);
    assert_eq!(tree["objects"]["line"]["bom"], expected);
    assert_eq!(
        cli(dir, &["cut-list", "design.json", "line"], true),
        json!([])
    );
    cli(dir, &["package", "design.json", "kit"], true);
    let kit = dir.join("kit");
    for (name, pads, rails) in [("line", 2, 4), ("carriage", 1, 2)] {
        let csv = fs::read_to_string(kit.join(format!("bom/{name}.csv"))).unwrap();
        assert_eq!(
            csv,
            format!(
                "ref,quantity,manufacturer,part_number,description,source_url\npad,{pads},,,,\nrail,{rails},\"Maker, Inc.\",\"R-12\",\"Rail,\n\"\"sealed\"\"\",\"https://catalog.example/rail?size=12#drawing\"\n"
            )
        );
    }
    let assembly = fs::read_to_string(kit.join("sheets/line_install.svg")).unwrap();
    for text in ["R-12", "Maker, Inc.", "M-1", "Carriage pad"] {
        assert!(
            assembly.contains(text),
            "{text} missing from assembly drawing"
        );
    }
    let manifest: Value =
        serde_json::from_slice(&fs::read(kit.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["purchased_parts"], json!({"rail":purchase}));
    assert_eq!(manifest["drawing_coverage"]["rail"], json!([]));
    let csv_hash = format!(
        "{:x}",
        Sha256::digest(fs::read(kit.join("bom/line.csv")).unwrap())
    );
    assert_eq!(manifest["sha256"]["bom/line.csv"], csv_hash);
    assert!(!kit.join("cuts/line.csv").exists());

    // Loss of a purchasing identity must leave both the existing package and the source revision intact.
    let mut invalid_part = p["parts"][0].clone();
    invalid_part["purchase"]
        .as_object_mut()
        .unwrap()
        .remove("part_number");
    let edit = json!([{"op":"put","kind":"part","item":invalid_part}]);
    fs::write(dir.join("edit.json"), serde_json::to_vec(&edit).unwrap()).unwrap();
    let original = fs::read(dir.join("design.json")).unwrap();
    let error = cli(dir, &["apply", "design.json", "edit.json"], false);
    assert!(error.to_string().contains("part_number"), "{error}");
    assert_eq!(fs::read(dir.join("design.json")).unwrap(), original);
    let mut broken = p;
    broken["parts"][0] = invalid_part;
    save(dir, &broken);
    cli(dir, &["package", "design.json", "incomplete"], false);
    assert!(!dir.join("incomplete").exists());
    assert_eq!(
        manifest["sha256"]["bom/line.csv"],
        format!(
            "{:x}",
            Sha256::digest(fs::read(kit.join("bom/line.csv")).unwrap())
        )
    );
}

#[test]
fn differently_sourced_parts_and_legacy_csv_stay_distinct() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let mut p = project();
    // A derived, machined part has its own definition and ordering status.
    p["parts"][1] = json!({"id":"pad","source":{"ref":"rail"},"features":[]});
    p["assemblies"] = json!([{"id":"line","instances":[{"id":"installed","ref":"pad"}]}]);
    save(dir, &p);
    cli(dir, &["package", "design.json", "kit"], true);
    assert_eq!(
        cli(dir, &["bom", "design.json", "line"], true),
        json!([{"ref":"pad","quantity":1}])
    );
    assert_eq!(
        fs::read_to_string(dir.join("kit/bom/line.csv")).unwrap(),
        "ref,quantity\npad,1\n"
    );
}

#[test]
fn standalone_purchased_component_can_be_packaged_without_any_sheet() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let mut p = project();
    p["parts"] = json!([{"id":"guard","purchase":{"manufacturer":"ACME","part_number":"G1","description":"Guard"},
        "features":[{"id":"fold","op":"bent_strip","width":10,"thickness":1,"legs":[8,8],
                     "bends":[90],"inner_radius":2,"k_factor":0.4}]}]);
    p["assemblies"] = json!([]);
    p["drawings"] = json!([]);
    save(dir, &p);
    cli(dir, &["package", "design.json", "purchased"], true);
    let kit = dir.join("purchased");
    assert_eq!(
        cli(dir, &["bom", "design.json", "guard"], true),
        json!([{"ref":"guard","quantity":1,"purchase":p["parts"][0]["purchase"]}])
    );
    assert_eq!(
        fs::read_to_string(kit.join("bom/guard.csv")).unwrap(),
        "ref,quantity,manufacturer,part_number,description,source_url\nguard,1,\"ACME\",\"G1\",\"Guard\",\n"
    );
    assert!(kit.join("models/guard.step").exists());
    assert!(!kit.join("flats/guard.dxf").exists());
}

#[test]
fn invalid_ordering_identities_name_the_part_and_field() {
    for (field, value) in [
        ("manufacturer", json!("  ")),
        ("part_number", json!("")),
        ("description", Value::Null),
        ("part_number", json!("A\nB")),
        ("source_url", json!("relative")),
        ("source_url", json!("file:///local")),
        ("source_url", json!("https:///missing-host")),
        ("source_url", Value::Null),
        ("unrecognized", json!(9)),
    ] {
        let mut p = project();
        p["parts"][0]["purchase"][field] = value;
        let p: Project = serde_json::from_value(p).unwrap();
        let error = format!(
            "{:#}",
            Model::build(&p).err().expect("must reject bad purchase")
        );
        assert!(
            error.contains("rail") && error.contains(field),
            "{field}: {error}"
        );
    }
    let mut p = project();
    p["assemblies"][0]["purchase"] = json!({"part_number":"CARR-2","description":"Carriage"});
    let p: Project = serde_json::from_value(p).unwrap();
    let error = Model::build(&p)
        .err()
        .expect("a purchased assembly needs a manufacturer")
        .to_string();
    assert!(
        error.contains("purchase") && error.contains("carriage") && error.contains("manufacturer"),
        "{error}"
    );
}

fn motor_project() -> Value {
    json!({
        "format":"cadex/1","units":"mm",
        "parts":[
            {"id":"case","features":[{"id":"housing","op":"box","size":[10,8,4]}],
             "datums":{"output":{"origin":[5,4,4]}}},
            {"id":"shaft","features":[{"id":"journal","op":"cylinder","diameter":4,"length":6}]},
            {"id":"rail","features":[{"id":"stock","op":"tube_member","width":6,"height":6,"wall":0.6,"length":10}]},
            {"id":"cover","features":[{"id":"fold","op":"bent_strip","width":5,"thickness":1,"legs":[5,5],"bends":[90],"inner_radius":1,"k_factor":0.35}]}
        ],
        "assemblies":[
            {"id":"motor","purchase":{"manufacturer":"Example Drives","part_number":"M-4743","description":"Gearmotor"},
             "parameters":{"angle":0},"instances":[{"id":"case","ref":"case"},
               {"id":"shaft","ref":"shaft","mate":{"to":"case","target":"output","joint":{"kind":"revolute","position":"angle"}}},
               {"id":"mount","ref":"mount","translation":[0,15,0]}]},
            {"id":"mount","instances":[{"id":"brace","ref":"rail"},{"id":"cover","ref":"cover","translation":[0,10,0]}]},
            {"id":"unit","instances":[{"id":"motor","ref":"motor"}]},
            {"id":"line","instances":[{"id":"first","ref":"unit"},
               {"id":"second","ref":"unit","translation":[45,0,0]},
               {"id":"spare","ref":"shaft","translation":[75,0,0]},
               {"id":"loose_brace","ref":"rail","translation":[75,20,0]}]}
        ],
        "drawings":[{"id":"install","ref":"line","parts_list":true,"overall_dimensions":false,"scale":1,
          "balloons":[{"path":"first/motor/case","point":[2,2,4],"view":"top","offset_mm":[-9,14]},
                     {"path":"second/motor/shaft","point":[0,0,6],"view":"top","offset_mm":[10,14]},
                     {"path":"spare","point":[0,0,6],"view":"top","offset_mm":[10,14]}]}]
    })
}

#[test]
fn purchased_motors_preserve_motion_and_issue_one_order_item_per_installation() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let mut p = motor_project();
    save(dir, &p);
    let order = json!([{"ref":"motor","quantity":2,"purchase":p["assemblies"][0]["purchase"]},
        {"ref":"rail","quantity":1},{"ref":"shaft","quantity":1}]);
    assert_eq!(cli(dir, &["bom", "design.json", "line"], true), order);
    assert_eq!(
        cli(dir, &["bom", "design.json", "line", "--physical"], true),
        json!([{"ref":"case","quantity":2},{"ref":"cover","quantity":2},{"ref":"rail","quantity":3},{"ref":"shaft","quantity":3}])
    );
    let parsed: Project = serde_json::from_value(p.clone()).unwrap();
    let model = Model::build(&parsed).unwrap();
    let catalog = cadex::design_tree::catalog();
    assert_eq!(
        catalog["assembly_metadata"]["purchase"],
        catalog["part_metadata"]["purchase"]
    );
    let tree = cadex::design_tree::tree(&parsed, &model, Some("motor")).unwrap();
    assert_eq!(
        tree["objects"]["motor"]["purchase"],
        p["assemblies"][0]["purchase"]
    );
    assert_eq!(tree["objects"]["motor"]["leaf_count"], 4);
    let (_, sheet) = cadex::assembly_sheet::prepare(&parsed, &model, &parsed.drawings[0]).unwrap();
    assert_eq!(sheet["parts_list"][0]["number"], "M-4743");
    assert_eq!(sheet["parts_list"][0]["quantity"], 2);
    let items: Vec<_> = sheet["balloons"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["item"].as_u64().unwrap())
        .collect();
    assert_eq!(items, vec![1, 1, 3]);
    let cut = cli(dir, &["cut-list", "design.json", "line"], true);
    assert_eq!(cut.as_array().unwrap().len(), 1);
    assert_eq!(cut[0]["ref"], "rail");
    assert_eq!(cut[0]["quantity"], 1);
    cli(dir, &["package", "design.json", "kit"], true);
    let kit = dir.join("kit");
    let manifest: Value =
        serde_json::from_slice(&fs::read(kit.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(
        manifest["vendor_internal_definitions"],
        json!(["case", "cover", "mount"])
    );
    assert_eq!(
        manifest["purchased_assemblies"]["motor"],
        p["assemblies"][0]["purchase"]
    );
    assert!(!kit.join("flats/cover.dxf").exists());
    assert!(!kit.join("bom/mount.csv").exists());
    assert!(!kit.join("cuts/motor.csv").exists());
    assert_eq!(
        fs::read_to_string(kit.join("bom/motor.csv")).unwrap(),
        "ref,quantity,manufacturer,part_number,description,source_url\nmotor,1,\"Example Drives\",\"M-4743\",\"Gearmotor\",\n"
    );
    assert!(
        fs::read_to_string(kit.join("sheets/install.svg"))
            .unwrap()
            .contains("M-4743")
    );
    let html = fs::read_to_string(kit.join("views/line.html")).unwrap();
    assert!(html.contains("first/motor/shaft") && html.contains("first/motor/case"));

    // Independently rotating the revolute joint preserves the case transform and the purchasing quantity.
    let poses = |dir: &Path| {
        let tree = cli(dir, &["tree", "design.json", "line"], true);
        tree["objects"]["line"]["occurrences"]
            .as_array()
            .unwrap()
            .iter()
            .map(|o| {
                (
                    o["path"].as_str().unwrap().to_owned(),
                    o["world_transform"].clone(),
                )
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let initial = poses(dir);
    p["assemblies"][0]["parameters"]["angle"] = json!(90);
    save(dir, &p);
    let turned = poses(dir);
    assert_eq!(initial["first/motor/case"], turned["first/motor/case"]);
    let shaft = &turned["first/motor/shaft"];
    assert!(shaft[0].as_f64().unwrap().abs() < 1e-10);
    assert_eq!(shaft[1], -1.);
    assert_eq!(shaft[4], 1.);
    assert_eq!(cli(dir, &["bom", "design.json", "line"], true), order);

    // A separately installed cover now needs a flat, while the two covers inside motors do not.
    p["assemblies"][3]["instances"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"loose_cover","ref":"cover","translation":[100,0,0]}));
    save(dir, &p);
    cli(dir, &["package", "design.json", "revised"], true);
    let revised = dir.join("revised");
    assert!(revised.join("flats/cover.dxf").exists());
    let bill = cli(dir, &["bom", "design.json", "line"], true);
    assert_eq!(bill[0], json!({"ref":"cover","quantity":1}));
    // The spare can have its own order number. The identical shafts inside motors remain covered.
    p["parts"][1]["purchase"] =
        json!({"manufacturer":"Example Spares","part_number":"R-17","description":"Spare rotor"});
    save(dir, &p);
    let bill = cli(dir, &["bom", "design.json", "line"], true);
    assert_eq!(
        bill[3],
        json!({"ref":"shaft","quantity":1,"purchase":p["parts"][1]["purchase"]})
    );
}

#[test]
fn a_supplier_only_assembly_package_can_have_no_fabrication_sheets() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let mut p = motor_project();
    p["assemblies"].as_array_mut().unwrap().truncate(2);
    p["drawings"] = json!([]);
    save(dir, &p);
    cli(dir, &["package", "design.json", "vendor"], true);
    let kit = dir.join("vendor");
    assert!(kit.join("bom/motor.csv").exists());
    assert!(kit.join("models/shaft.step").exists());
    assert!(!kit.join("bom/mount.csv").exists());
    assert!(!kit.join("cuts").exists());
    assert!(!kit.join("flats/cover.dxf").exists());
}
