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
    p["assemblies"][0]["purchase"] = p["parts"][0]["purchase"].clone();
    let p: Project = serde_json::from_value(p).unwrap();
    let error = Model::build(&p)
        .err()
        .expect("an assembly cannot be an orderable leaf")
        .to_string();
    assert!(
        error.contains("purchase") && error.contains("carriage"),
        "{error}"
    );
}
