use cadex::{
    inspection,
    project::{self, Model},
    viewer,
};
use cadrum::DVec3;
use serde::Deserialize;
use serde_json::json;
use std::{collections::BTreeMap, fs};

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
}
#[derive(Deserialize)]
struct Face {
    occurrence: String,
    part: String,
    face_index: usize,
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
                .any(|r| r["face_index"] == face.face_index)
        );
    }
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
