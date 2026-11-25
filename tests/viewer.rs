use cadex::{
    inspection,
    project::{self, Model},
    viewer,
};
use cadrum::DVec3;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, process::Command};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Scene {
    vertices: Vec<[f64; 3]>,
    normals: Vec<[f64; 3]>,
    indices: Vec<usize>,
    face_indices: Vec<usize>,
    faces: Vec<Face>,
    edges: Vec<Edge>,
    bounds: [f64; 6],
    revision: Option<String>,
    occurrences: Vec<Occurrence>,
    dimensions: Vec<Value>,
    dimension_warnings: Vec<Value>,
}
#[derive(Deserialize)]
struct Occurrence {
    path: String,
    part: String,
    bounds_mm: [f64; 6],
    vertices_mm: Vec<[f64; 3]>,
}
#[derive(Deserialize)]
struct Face {
    occurrence: String,
    part: String,
    face_index: usize,
    surface: Option<Value>,
}
#[derive(Deserialize)]
struct Edge {
    occurrence: String,
    points: Vec<[f64; 3]>,
}

fn embedded(html: &str) -> Scene {
    let (start, _) = html.split_once(";</script>").unwrap();
    let (_, document) = start.rsplit_once("const data=").unwrap();
    serde_json::from_str(document).unwrap()
}

#[test]
fn repeated_rotated_boxes_have_twelve_true_edges_and_pickable_local_faces() {
    let mut project = project::empty();
    project::import_step(
        &mut project,
        "jig",
        include_bytes!("fixtures/freecad-nested.step"),
    )
    .unwrap();
    let model = Model::build(&project).unwrap();
    let html = viewer::html(&model, "jig", Some("checked-revision")).unwrap();
    let scene = embedded(&html);
    assert_eq!(scene.revision.as_deref(), Some("checked-revision"));
    let native_bounds = model.shape("jig").unwrap().bounds();
    assert_eq!(scene.occurrences.len(), 4);
    for occ in &scene.occurrences {
        let leaf = model
            .leaves("jig")
            .unwrap()
            .iter()
            .find(|l| l.path == occ.path)
            .unwrap();
        assert_eq!(occ.part, leaf.reference);
        let world = model
            .shape(&leaf.reference)
            .unwrap()
            .transformed(leaf.transform)
            .unwrap();
        assert!(
            occ.bounds_mm
                .iter()
                .zip(world.bounds())
                .all(|(a, b)| (a - b).abs() < 1e-7)
        );
        assert_eq!(occ.vertices_mm.len(), 8);
        for point in &occ.vertices_mm {
            for (i, v) in point.iter().enumerate() {
                assert!(
                    (v - occ.bounds_mm[i]).abs() < 1e-6 || (v - occ.bounds_mm[i + 3]).abs() < 1e-6
                );
            }
        }
    }
    assert!(
        scene
            .bounds
            .iter()
            .zip(native_bounds)
            .all(|(a, b)| (a - b).abs() < 1e-10)
    );
    assert_eq!(scene.normals.len(), scene.vertices.len());
    assert_eq!(scene.indices.len(), 12 * 3 * 4);
    assert_eq!(scene.face_indices.len(), scene.indices.len() / 3);
    let mut counts = BTreeMap::new();
    for edge in &scene.edges {
        let a = DVec3::from_array(edge.points[0]);
        let b = DVec3::from_array(*edge.points.last().unwrap());
        let delta = (a - b).abs();
        assert_eq!(
            delta.to_array().iter().filter(|v| **v > 1e-6).count(),
            1,
            "a tessellation diagonal appeared among the box edges"
        );
        assert!(
            [2., 3., 7.]
                .iter()
                .any(|len| (delta.length() - len).abs() < 1e-6)
        );
        *counts.entry(edge.occurrence.as_str()).or_insert(0) += 1;
    }
    assert_eq!(
        counts,
        BTreeMap::from([
            ("Front/Left", 12),
            ("Front/Right", 12),
            ("Rear/Left", 12),
            ("Rear/Right", 12)
        ])
    );
    let mut samples = BTreeMap::new();
    for (tri, &face_number) in scene.indices.chunks_exact(3).zip(&scene.face_indices) {
        let world = |i| DVec3::from_array(scene.vertices[tri[i]]);
        let (a, b, c) = (world(0), world(1), world(2));
        let normal = (b - a).cross(c - a).normalize();
        assert!(
            tri.iter()
                .all(|&i| DVec3::from_array(scene.normals[i]).distance(normal) < 1e-7)
        );
        samples.entry(face_number).or_insert((a + b + c) / 3.);
    }
    assert_eq!(samples.len(), 24);
    for (id, point) in samples {
        let face = &scene.faces[id];
        let surface = face.surface.as_ref().unwrap();
        assert_eq!(surface["kind"], "plane");
        let n = DVec3::from_array(serde_json::from_value(surface["normal"].clone()).unwrap());
        let origin =
            DVec3::from_array(serde_json::from_value(surface["origin_mm"].clone()).unwrap());
        assert!((point - origin).dot(n).abs() < 1e-7);
        assert_eq!(face.part, project.parts[0]["id"].as_str().unwrap());
        let hit = inspection::surface(
            &model,
            "jig",
            Some(&face.occurrence),
            point.to_array(),
            1e-6,
        )
        .unwrap();
        assert!(
            hit["matches"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["face_index"] == face.face_index
                    && DVec3::from_array(serde_json::from_value(r["normal"].clone()).unwrap())
                        .distance(n)
                        < 1e-7)
        );
    }
}

#[test]
fn inclined_cylinder_exports_native_radius_axis_bounds_and_topological_vertices() {
    let mut p = project::empty();
    p.parts.push(json!({"id":"pin","features":[{"id":"shaft","op":"cylinder","diameter":6.6,"length":10,"origin":[2,3,4]}]}));
    p.assemblies.push(json!({"id":"station","instances":[{"id":"tilted","ref":"pin","translation":[16,7,3],"rotation":{"axis":[0,1,0],"degrees":37}}]}));
    let model = Model::build(&p).unwrap();
    let scene = embedded(&viewer::project_html(&p, &model, "station", None).unwrap());
    assert!(scene.dimensions.is_empty());
    let occ = &scene.occurrences[0];
    assert_eq!(occ.path, "tilted");
    assert_eq!(occ.vertices_mm.len(), 2); // circle seam vertex at each end
    let side = scene
        .faces
        .iter()
        .find_map(|f| f.surface.as_ref().filter(|s| s["kind"] == "cylinder"))
        .unwrap();
    assert!((side["diameter_mm"].as_f64().unwrap() - 6.6).abs() < 1e-12);
    let angle = 37_f64.to_radians();
    let axis = DVec3::new(angle.sin(), 0., angle.cos());
    let start = DVec3::new(
        16. + 2. * angle.cos() + 4. * angle.sin(),
        10.,
        3. - 2. * angle.sin() + 4. * angle.cos(),
    );
    let origin = DVec3::from_array(serde_json::from_value(side["origin_mm"].clone()).unwrap());
    let exported_axis = DVec3::from_array(serde_json::from_value(side["axis"].clone()).unwrap());
    assert!(
        axis.cross(exported_axis).length() < 1e-12 && (start - origin).cross(axis).length() < 1e-12
    );
    let mut end_z = Vec::new();
    for &v in &occ.vertices_mm {
        let d = DVec3::from_array(v) - start;
        assert!((d.cross(axis).length() - 3.3).abs() < 1e-9);
        end_z.push(d.dot(axis));
    }
    end_z.sort_by(f64::total_cmp);
    assert!(end_z[0].abs() < 1e-9 && (end_z[1] - 10.).abs() < 1e-9);
    // The world AABB of an inclined cylinder is generally smaller than its
    // transformed local bounding box. Compare with the exact analytic envelope.
    let padding = DVec3::new(3.3 * angle.cos(), 3.3, 3.3 * angle.sin());
    let lo = start - padding;
    let hi = start + 10. * axis + padding;
    for (observed, wanted) in occ
        .bounds_mm
        .iter()
        .zip([lo.x, lo.y, lo.z, hi.x, hi.y, hi.z])
    {
        assert!((observed - wanted).abs() < 2e-6, "{observed} != {wanted}");
    }
}

#[test]
fn exported_and_packaged_views_include_the_same_resolved_authored_dimensions() {
    let tmp = tempfile::tempdir().unwrap();
    let project = tmp.path().join("plate.json");
    let mut spec: Value = serde_json::from_slice(include_bytes!("../examples/plate.json")).unwrap();
    spec["drawings"][0]["dimensions"] = json!([{"view":"top","axis":"x","from":[0,0],"to":[{"expr":"width"},0],"at":-5,"tolerance":"±0.1"}]);
    fs::write(&project, serde_json::to_vec(&spec).unwrap()).unwrap();
    let exe = env!("CARGO_BIN_EXE_cadex");
    let html = tmp.path().join("plate.html");
    for (cmd, args) in [
        ("export", vec!["plate".as_ref(), html.as_os_str()]),
        ("package", vec!["package".as_ref()]),
    ] {
        let res = Command::new(exe)
            .current_dir(tmp.path())
            .arg(cmd)
            .arg(&project)
            .args(args)
            .output()
            .unwrap();
        assert!(
            res.status.success(),
            "{}",
            String::from_utf8_lossy(&res.stdout)
        );
    }
    let export = embedded(&fs::read_to_string(html).unwrap());
    let packaged =
        embedded(&fs::read_to_string(tmp.path().join("package/views/plate.html")).unwrap());
    assert_eq!(export.dimensions, packaged.dimensions);
    assert!(export.dimension_warnings.is_empty() && packaged.dimension_warnings.is_empty());
    assert!(
        export
            .dimensions
            .iter()
            .any(|d| d["kind"] == "linear" && d["value"] == 100. && d["occurrence"] == "plate")
    );
    assert!(
        export.dimensions.iter().any(|d| d["kind"] == "diameter"
            && d["value"].as_f64().is_some_and(|x| (x - 6.6).abs() < 1e-8))
    );
}

#[test]
fn offline_view_keeps_valid_dimensions_while_manufacturing_rejects_a_broken_sheet() {
    let tmp = tempfile::tempdir().unwrap();
    let project = tmp.path().join("plate.json");
    let mut spec: Value = serde_json::from_slice(include_bytes!("../examples/plate.json")).unwrap();
    spec["drawings"].as_array_mut().unwrap().insert(
        0,
        json!({
            "id":"unfinished_detail","ref":"plate","title":"Unfinished plate detail",
            "dimensions":[{"view":"top","axis":"z","from":[0,0],"to":[5,5],"at":-5}]
        }),
    );
    fs::write(&project, serde_json::to_vec(&spec).unwrap()).unwrap();
    let cli = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_cadex"))
            .current_dir(tmp.path())
            .args(args)
            .output()
            .unwrap()
    };
    let html = cli(&["export", "plate.json", "plate", "plate.html"]);
    assert!(
        html.status.success(),
        "{}",
        String::from_utf8_lossy(&html.stdout)
    );
    let scene = embedded(&fs::read_to_string(tmp.path().join("plate.html")).unwrap());
    assert!(!scene.vertices.is_empty());
    assert!(
        scene
            .dimensions
            .iter()
            .any(|d| d["drawing"] == "plate_detail" && d["kind"] == "diameter")
    );
    assert!(
        scene
            .dimensions
            .iter()
            .all(|d| d["drawing"] != "unfinished_detail")
    );
    assert_eq!(scene.dimension_warnings.len(), 1);
    let warning = &scene.dimension_warnings[0];
    assert_eq!(warning["drawing"], "unfinished_detail");
    assert_eq!(warning["subject"], "plate");
    assert!(warning["message"].as_str().unwrap().contains("axis"));
    for result in [
        cli(&["validate", "plate.json"]),
        cli(&["package", "plate.json", "package"]),
    ] {
        assert!(!result.status.success());
        let error: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(error["ok"], false);
        assert!(error["error"].as_str().unwrap().contains("axis"));
    }
    assert!(!tmp.path().join("package").exists());
}

#[test]
fn circular_rims_and_smooth_normals_follow_the_analytic_cylinder() {
    let mut project = project::empty();
    project.parts.push(json!({"id":"MODEL_DATA","features":[{"id":"shaft","op":"cylinder","diameter":16,"length":12}]}));
    let model = Model::build(&project).unwrap();
    let html = viewer::html(&model, "MODEL_DATA", Some("</script>&markup")).unwrap();
    assert!(!html.contains("</script>&markup"));
    let scene = embedded(&html);
    assert_eq!(scene.revision.as_deref(), Some("</script>&markup"));
    let rims: Vec<_> = scene.edges.iter().filter(|e| e.points.len() > 4).collect();
    assert_eq!(rims.len(), 2);
    for edge in rims {
        let h = edge.points[0][2];
        assert!(h.abs() < 1e-7 || (h - 12.).abs() < 1e-7);
        assert!(
            edge.points
                .iter()
                .all(|p| (p[0].hypot(p[1]) - 8.).abs() < 1e-7 && (p[2] - h).abs() < 1e-7)
        );
        assert!(
            DVec3::from_array(edge.points[0])
                .distance(DVec3::from_array(*edge.points.last().unwrap()))
                < 1e-7
        );
    }
    let mut side_normals = 0;
    for (p, n) in scene.vertices.iter().zip(&scene.normals) {
        if n[2].abs() < 1e-7 {
            let radial = DVec3::new(p[0], p[1], 0.).normalize();
            assert!(radial.distance(DVec3::from_array(*n)) < 1e-6);
            side_normals += 1;
        }
    }
    assert!(side_normals > 16);
    let file = tempfile::NamedTempFile::new().unwrap();
    viewer::write(&model, "MODEL_DATA", file.path()).unwrap();
    let exported = fs::read_to_string(file.path()).unwrap();
    assert!(embedded(&exported).revision.is_none());
    assert!(viewer::write(&model, "missing", file.path()).is_err());
    assert_eq!(fs::read_to_string(file.path()).unwrap(), exported);
}

#[test]
fn gear_train_triangle_indices_match_the_located_tooth_faces() {
    let project = cadex::json_io::project(include_bytes!("../examples/gear_train.json")).unwrap();
    let model = Model::build(&project).unwrap();
    let scene = embedded(&viewer::html(&model, "train", None).unwrap());
    let leaves = model.leaves("train").unwrap();
    let mut placed = BTreeMap::new();
    let mut expected_records = 0;
    let mut has_shared_face = false;
    for occurrence in leaves {
        let shape = model.shape(&occurrence.reference).unwrap();
        let mut pointers = std::collections::BTreeSet::new();
        for face in shape.0.iter().flat_map(|s| s.iter_face()) {
            has_shared_face |= !pointers.insert(face.id());
            expected_records += 1;
        }
        let world = shape.transformed(occurrence.transform).unwrap();
        placed.insert(&occurrence.path, (&occurrence.reference, world));
    }
    assert!(
        has_shared_face,
        "The regression needs distinct located faces with the same TShape pointer"
    );
    assert_eq!(scene.faces.len(), expected_records);
    assert_eq!(scene.face_indices.len() * 3, scene.indices.len());
    let mut samples = vec![(0., DVec3::ZERO); scene.faces.len()];
    for (tri, &id) in scene.indices.chunks_exact(3).zip(&scene.face_indices) {
        let surface = scene
            .faces
            .get(id)
            .expect("triangle references a missing occurrence face");
        assert!(placed.contains_key(&surface.occurrence));
        let world =
            |i: usize| DVec3::from_array(*scene.vertices.get(tri[i]).expect("invalid vertex"));
        let (a, b, c) = (world(0), world(1), world(2));
        let area = (b - a).cross(c - a).length_squared();
        if area > samples[id].0 {
            samples[id] = (area, (a + b + c) / 3.);
        }
    }
    for (record, (area, sample)) in scene.faces.iter().zip(samples) {
        assert!(
            area > 0.,
            "no triangles for {} face {}",
            record.occurrence,
            record.face_index
        );
        let (part, world) = &placed[&record.occurrence];
        assert_eq!(record.part.as_str(), part.as_str());
        let face = world
            .0
            .iter()
            .flat_map(|s| s.iter_face())
            .nth(record.face_index)
            .unwrap();
        let distance = face.project(sample).0.distance(sample);
        assert!(
            distance <= 0.03,
            "{} face {} misses its own triangle by {distance} mm",
            record.occurrence,
            record.face_index
        );
    }
}
