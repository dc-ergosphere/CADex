use cadex::project::{Model, Project};
use serde_json::{Value, json};

fn design() -> Value {
    json!({"format":"cadex/1","units":"mm","parameters":{"belt_width":100,"allowance":0.1},
    "parts":[{"id":"idler","parameters":{"roller_face":"belt_width+4"},
        "features":[{"id":"shaft","op":"cylinder","diameter":18,"length":"roller_face"}]}],
    "assemblies":[{"id":"station","parameters":{"gap":2},"instances":[
        {"id":"first","ref":"idler"},
        {"id":"second","ref":"idler","translation":[{"expr":"18+gap"},0,0]}]}],
    "checks":[
        {"id":"face_length","ref":"idler","metric":"z_mm","expected":{"expr":"roller_face"},
            "tolerance":{"expr":"allowance/2"}},
        {"id":"guard_gap","ref":"station","metric":"clearance_mm","first":"first","second":"second",
            "minimum":{"expr":"gap-allowance"},"maximum":{"expr":"gap+allowance"}},
        {"id":"body_count","ref":"station","metric":"solids","maximum":2},
        {"id":"min_bodies","ref":"idler","metric":"solids","minimum":1}
    ]})
}

#[test]
fn revised_object_scope_drives_expected_tolerance_and_inclusive_bounds() {
    let mut doc = design();
    for width in [100, 150] {
        doc["parameters"]["belt_width"] = json!(width);
        let project: Project = serde_json::from_value(doc.clone()).unwrap();
        let m = Model::build(&project).unwrap();
        let valid = m.checks(&project).unwrap();
        assert_eq!(valid.len(), 4);
        let length = m.check_report(&project, "face_length").unwrap();
        assert_eq!(length["expected"], json!((width + 4) as f64));
        assert_eq!(length["tolerance"], 0.05);
        // Preserve the pre-existing scalar validation record at its public entry point.
        assert_eq!(valid[0].as_object().unwrap().len(), 4);
        let gap = m.check_report(&project, "guard_gap").unwrap();
        assert_eq!(gap["status"], "passed");
        assert_eq!(gap["minimum"], 1.9);
        assert_eq!(gap["maximum"], 2.1);
        assert!((gap["actual"].as_f64().unwrap() - 2.).abs() < 1e-7);
        assert_eq!(
            gap["geometry"]["witness_first_mm"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
        assert_eq!(valid[2]["actual"], 2.);
        assert_eq!(valid[3]["actual"], 1.);
    }
}

#[test]
fn rejected_limits_have_numeric_evidence_and_invalid_combinations_are_errors() {
    let mut doc = design();
    for (field, value) in [("minimum", 3), ("maximum", 1)] {
        let c = doc["checks"][1].as_object_mut().unwrap();
        c.remove("minimum");
        c.remove("maximum");
        c.insert(field.into(), json!(value));
        let p: Project = serde_json::from_value(doc.clone()).unwrap();
        let m = Model::build(&p).unwrap();
        let r = m.check_report(&p, "guard_gap").unwrap();
        assert_eq!(r["status"], "failed");
        let error = m.checks(&p).unwrap_err();
        let failure = error
            .downcast_ref::<cadex::project::CheckFailure>()
            .unwrap();
        assert_eq!(failure.0, r);
        let message = error.to_string();
        for text in ["guard_gap", "first", "second", field] {
            assert!(message.contains(text), "{message}");
        }
    }
    for extra in [
        json!({"minimum":2,"maximum":1}),
        json!({"minimum":1,"tolerance":1}),
        json!({"minimum":1,"expected":2}),
        json!({"maximum":null}),
        json!({"expected":{"expr":"missing"},"tolerance":1}),
    ] {
        let mut broken = json!({"id":"v","ref":"idler","metric":"x_mm"});
        broken
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        doc["checks"] = json!([broken]);
        let p: Project = serde_json::from_value(doc.clone()).unwrap();
        let m = Model::build(&p).unwrap();
        assert!(m.check_report(&p, "v").is_err());
    }
}
