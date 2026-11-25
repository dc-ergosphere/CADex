use cadex::{
    hole_map,
    project::{Model, Project},
};
use cadrum::DVec3;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, path::Path, process::Command};

fn source() -> Project {
    serde_json::from_str(include_str!("../examples/drill-block.json")).unwrap()
}
fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 2e-7, "{a} differs from {b}");
}
fn vector(a: [f64; 3], b: [f64; 3]) {
    for (x, y) in a.into_iter().zip(b) {
        near(x, y);
    }
}
fn locate(p: [f64; 3]) -> [f64; 3] {
    let (s, c) = 30_f64.to_radians().sin_cos();
    [
        120. + c * p[0] + s * p[2],
        25. + p[1],
        40. - s * p[0] + c * p[2],
    ]
}
fn reverse() -> Value {
    json!({"id":"reverse","ref":"drill_block","face_point":[35,42,0],"origin":[72,4,0],"outward":[0,0,-1],"x_direction":[0,1,0]})
}

#[test]
fn datum_reports_located_shaft_axes_both_as_installed_and_as_derived_stock() {
    let mut p = source();
    p.parts.push(json!({"id":"transformed","source":{"ref":"drill_block","rotation":{"axis":[0,1,0],"degrees":30},"translation":[120,25,40]},"features":[]}));
    let m = Model::build(&p).unwrap();
    let local = hole_map::measure(&m, &p.hole_setups[0]).unwrap();
    let mut derived = p.hole_setups[1].clone();
    derived["ref"] = json!("transformed");
    derived.as_object_mut().unwrap().remove("occurrence");
    for def in [&p.hole_setups[1], &derived] {
        let map = hole_map::measure(&m, def).unwrap();
        vector(map.frame.origin_mm, locate([72., 4., 16.]));
        let z = DVec3::from_array(map.frame.z_axis);
        vector(z.to_array(), [0.5, 0., 30_f64.to_radians().cos()]);
        vector(
            DVec3::from_array(map.frame.x_axis)
                .cross(DVec3::from_array(map.frame.y_axis))
                .to_array(),
            z.to_array(),
        );
        assert_eq!(map.holes.len(), 4);
        assert_eq!(map.other_openings.len(), 1);
        assert_eq!(map.other_openings[0].classification, "external_boss");
        let expected = [
            ([30., 12.], 7., "cylindrical", "blind_flat", 9.),
            ([8., 16.], 11.5, "counterbore", "through", 16.),
            ([30., 50.], 10., "countersink", "through", 16.),
            ([6., 60.], 5., "cylindrical", "through", 16.),
        ];
        for ((local, h), (xy, diameter, entry, end, depth)) in
            local.holes.iter().zip(&map.holes).zip(expected)
        {
            near(h.xy_mm[0], xy[0]);
            near(h.xy_mm[1], xy[1]);
            near(h.entry_diameter_mm, diameter);
            near(h.depth_mm.unwrap(), depth);
            vector(h.center_world_mm, locate(local.center_world_mm));
            vector(h.axis_world.unwrap(), (-z).to_array());
            assert_eq!(
                (&*h.label, h.entry, h.termination),
                (&*local.label, entry, end)
            );
        }
        let counter = &map.holes[1].stages;
        assert_eq!(counter.len(), 2);
        near(counter[0].to_mm, 5.5);
        near(counter[1].start_diameter_mm, 6.5);
        let cone = &map.holes[2].stages;
        assert_eq!(cone.len(), 2);
        near(cone[0].included_angle_deg.unwrap(), 90.);
        near(cone[0].to_mm, 2.75);
        near(cone[1].end_diameter_mm, 4.5);
    }
}

#[test]
fn back_face_traces_stepped_holes_from_small_end_and_separates_two_blind_sockets() {
    let p = source();
    let m = Model::build(&p).unwrap();
    let map = hole_map::measure(&m, &reverse()).unwrap();
    assert_eq!(map.holes.len(), 5);
    assert!(map.other_openings.is_empty());
    let find = |x: i32, y: i32| {
        map.holes
            .iter()
            .find(|h| {
                h.center_world_mm[0].round() as i32 == x && h.center_world_mm[1].round() as i32 == y
            })
            .unwrap()
    };
    for (x, y) in [(60, 34), (42, 29)] {
        let h = find(x, y);
        assert_eq!(h.termination, "blind_flat");
        near(h.depth_mm.unwrap(), 5.);
        near(h.entry_diameter_mm, 6.);
    }
    let h = find(56, 12);
    assert_eq!((h.entry, h.termination), ("cylindrical", "through"));
    near(h.depth_mm.unwrap(), 16.);
    assert_eq!(h.stages.len(), 2);
    near(h.stages[0].to_mm, 10.5);
    near(h.stages[1].end_diameter_mm, 11.5);
    let sink = find(22, 34);
    assert_eq!(sink.stages.len(), 2);
    near(sink.stages[1].from_mm, 13.25);
    near(sink.stages[1].end_diameter_mm, 10.);
}

#[test]
fn rejects_false_face_witnesses_bad_frames_and_ambiguous_assembly_selections() {
    let p = source();
    let m = Model::build(&p).unwrap();
    for (key, value) in [
        ("face_point", json!([12, 10, 16])),
        ("face_point", json!([14.5, 10, 16])),
        ("face_point", json!([35, 42, 16.005])),
        ("origin", json!([72, 4, 15.99])),
        ("outward", json!([0, 0, -1])),
        ("outward", json!([0, 0, 0])),
        ("x_direction", json!([0, 1, 0.02])),
        ("x_direction", json!([0, 0, 0])),
        ("number", json!(" ")),
    ] {
        let mut spec = p.hole_setups[0].clone();
        spec[key] = value;
        assert!(hole_map::measure(&m, &spec).is_err(), "{spec}");
    }
    for path in [Value::Null, json!("unknown/nested")] {
        let mut spec = p.hole_setups[1].clone();
        spec["occurrence"] = path;
        assert!(hole_map::measure(&m, &spec).is_err());
    }
}

#[test]
fn interrupted_wall_and_blocked_axis_never_become_an_accessible_through_hole() {
    let mut p = source();
    let def = p.hole_setups[0].clone();
    p.parts[0]["features"].as_array_mut().unwrap().push(
        json!({"id":"cross_cut","op":"holes","centers":[[0,10,8]],"axis":[1,0,0],"diameter":2}),
    );
    let m = Model::build(&p).unwrap();
    let map = hole_map::measure(&m, &def).unwrap();
    let h = map.holes.iter().find(|h| h.xy_mm == [6., 60.]).unwrap();
    assert_eq!(h.termination, "interrupted");
    assert!(h.reason.is_some() && h.depth_mm.is_none());
    vector(h.axis_world.unwrap(), [0., 0., -1.]);
    let mut p = source();
    let f = p.parts[0]["features"].as_array_mut().unwrap();
    f.extend([
        json!({"id":"bridge_post","op":"box","origin":[0,5,16],"size":[4,10,14]}),
        json!({"id":"bridge_roof","op":"box","origin":[0,5,28],"size":[18,10,2]}),
    ]);
    let map = hole_map::measure(&Model::build(&p).unwrap(), &def).unwrap();
    assert_eq!(map.holes.len(), 3);
    assert!(
        map.other_openings
            .iter()
            .any(|o| o.classification == "blocked_approach" && o.xy_mm == Some([6., 60.]))
    );
}

#[test]
fn pointed_drill_depth_and_internal_chamber_breakout_are_distinguished() {
    let mut p = source();
    p.parts.push(json!({"id":"drill_tool","features":[
        {"id":"shank","op":"cylinder","origin":[0,0,6],"diameter":4,"length":12},
        {"id":"tip","op":"cone","origin":[0,0,6],"axis":[0,0,-1],"base_diameter":4,"end_diameter":0,"length":2}
    ]}));
    p.parts
        .push(json!({"id":"void_tool","features":[{"id":"void","op":"box","size":[12,12,4]}]}));
    let ops = p.parts[0]["features"].as_array_mut().unwrap();
    ops[2]["depth"] = json!(8);
    ops.extend([json!({"id":"pointed","op":"linked_solid","mode":"cut","ref":"drill_tool","translation":[32,22,0]}),
        json!({"id":"internal_chamber","op":"linked_solid","mode":"cut","ref":"void_tool","translation":[6,4,4]})]);
    let model = Model::build(&p).unwrap();
    let map = hole_map::measure(&model, &p.hole_setups[0]).unwrap();
    let tip = map.holes.iter().find(|h| h.xy_mm == [18., 40.]).unwrap();
    assert_eq!(tip.termination, "blind_point", "{:?}", tip.reason);
    assert_eq!(tip.stages.len(), 2);
    near(tip.stages[0].to_mm, 10.);
    near(tip.stages[1].to_mm, 12.);
    near(tip.stages[1].end_diameter_mm, 0.);
    near(tip.stages[1].included_angle_deg.unwrap(), 90.);
    let cut = map.holes.iter().find(|h| h.xy_mm == [6., 60.]).unwrap();
    assert_eq!(cut.termination, "interrupted", "{:?}", cut.reason);
    assert!(cut.depth_mm.is_none());
    near(cut.stages[0].to_mm, 8.);
}

#[test]
fn a_multi_page_setup_repeats_the_label_and_machine_frame_at_a_stage_break() {
    let mut p = source();
    let mut centers = Vec::new();
    for i in 0..11 {
        centers.push(json!([5 + 6 * i, 12, 16]));
    }
    p.parts[0]["features"] = json!([{"id":"blank","op":"box","size":[76,48,16]},
        {"id":"pattern","op":"holes","axis":[0,0,-1],"centers":centers,"diameter":2,"counterbore":{"depth":2,"diameter":3.5}}]);
    let model = Model::build(&p).unwrap();
    let chart = hole_map::measure(&model, &p.hole_setups[0]).unwrap();
    assert_eq!(chart.holes.len(), 11);
    let bytes = chart.pdf().unwrap();
    let doc = String::from_utf8_lossy(&bytes);
    assert!(doc.contains("/Count 2 "));
    assert_eq!(doc.matches("(H11)").count(), 4);
    assert_eq!(doc.matches("Machine zero in drill_block").count(), 2);
}

fn run(dir: &Path, args: &[&str], ok: bool) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_cadex"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&out.stderr)));
    assert_eq!(out.status.success(), ok, "{args:?} {v}");
    v
}
fn write(dir: &Path, name: &str, v: &Value) {
    fs::write(dir.join(name), serde_json::to_vec(v).unwrap()).unwrap();
}

#[test]
fn cli_revision_updates_tables_and_associative_sheet_and_package_detects_a_rehashed_bad_depth() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(
        dir.join("block.json"),
        include_bytes!("../examples/drill-block.json"),
    )
    .unwrap();
    let measure = || {
        run(
            dir,
            &[
                "hole-map",
                "block.json",
                "installed_setup",
                "--csv",
                "chart.csv",
                "--pdf",
                "chart.pdf",
            ],
            true,
        )["result"]
            .clone()
    };
    let initial = measure();
    let before = fs::read(dir.join("chart.csv")).unwrap();
    let spec = source().hole_setups[0].clone();
    let mut renamed = spec.clone();
    renamed["number"] = json!("DB-209");
    write(
        dir,
        "edit.json",
        &json!([{"op":"parameter.set","part":"drill_block","name":"pattern_shift","value":3.25},{"op":"put","kind":"hole_setup","item":renamed}]),
    );
    run(dir, &["apply", "block.json", "edit.json"], true);
    let after = measure();
    assert_eq!(initial["frame"], after["frame"]);
    assert_ne!(before, fs::read(dir.join("chart.csv")).unwrap());
    for (p, q) in initial["holes"]
        .as_array()
        .unwrap()
        .iter()
        .zip(after["holes"].as_array().unwrap())
    {
        near(
            p["xy_mm"][0].as_f64().unwrap(),
            q["xy_mm"][0].as_f64().unwrap(),
        );
        near(
            p["xy_mm"][1].as_f64().unwrap() - 3.25,
            q["xy_mm"][1].as_f64().unwrap(),
        );
        assert_eq!(p["entry"], q["entry"]);
        near(
            p["depth_mm"].as_f64().unwrap(),
            q["depth_mm"].as_f64().unwrap(),
        );
    }
    run(
        dir,
        &["export", "block.json", "block_sheet", "reference.svg"],
        true,
    );
    let drawing = fs::read_to_string(dir.join("reference.svg")).unwrap();
    assert!(drawing.contains("DB-209") && drawing.contains("DB-202"));
    let good_source = fs::read(dir.join("block.json")).unwrap();
    write(
        dir,
        "remove.json",
        &json!([{"op":"remove","kind":"hole_setup","id":"top_setup"}]),
    );
    run(dir, &["apply", "block.json", "remove.json"], false);
    assert_eq!(fs::read(dir.join("block.json")).unwrap(), good_source);
    run(dir, &["package", "block.json", "kit"], true);
    run(dir, &["verify-package", "kit", "--manufacturing"], true);
    let path = "setups/installed_setup.csv";
    let kit = dir.join("kit");
    let chart = kit.join(path);
    let bytes = fs::read(&chart).unwrap();
    assert_eq!(bytes, fs::read(dir.join("chart.csv")).unwrap());
    let mut r = csv::Reader::from_reader(bytes.as_slice());
    let mut wr = csv::Writer::from_writer(Vec::new());
    wr.write_record(r.headers().unwrap()).unwrap();
    for row in r.records() {
        let mut row: Vec<_> = row.unwrap().iter().map(str::to_owned).collect();
        if row[19] == "H1" {
            row[32] = "300".into();
        }
        wr.write_record(row).unwrap();
    }
    let bad = wr.into_inner().unwrap();
    fs::write(chart, &bad).unwrap();
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(kit.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["hole_setups"].as_object().unwrap().len(), 2);
    manifest["sha256"][path] = json!(format!("{:x}", Sha256::digest(bad)));
    write(&kit, "manifest.json", &manifest);
    let evidence = run(dir, &["verify-package", "kit", "--manufacturing"], false).to_string();
    assert!(evidence.contains("invalid_hole_setup"), "{evidence}");
}
