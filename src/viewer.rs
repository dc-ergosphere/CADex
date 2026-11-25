use crate::{kernel::Shape, project::Model};
use anyhow::Result;
use serde_json::{Value, json};
use std::{collections::HashMap, fs, path::Path};

#[derive(Default)]
struct Scene {
    vertices: Vec<[f64; 3]>,
    indices: Vec<usize>,
    face_indices: Vec<usize>,
    faces: Vec<Value>,
}

impl Scene {
    fn append(&mut self, shape: &Shape, path: &str, part: &str) -> Result<()> {
        let mesh = shape.mesh().map_err(anyhow::Error::msg)?;
        let offset = self.vertices.len();
        self.vertices
            .extend(mesh.vertices.iter().map(|p| p.to_array()));
        self.indices.extend(mesh.indices.iter().map(|i| i + offset));
        let mut faces = HashMap::new();
        for (ordinal, face) in shape.0.iter().flat_map(|s| s.iter_face()).enumerate() {
            faces.insert(face.id(), self.faces.len());
            self.faces
                .push(json!({"occurrence":path,"part":part,"face_index":ordinal}));
        }
        for face in &mesh.face_ids {
            self.face_indices.push(
                *faces
                    .get(face)
                    .ok_or_else(|| anyhow::anyhow!("Unresolved tessellated face {face}"))?,
            );
        }
        Ok(())
    }
}

pub fn write(model: &Model, id: &str, path: &Path) -> Result<()> {
    fs::write(path, html(model, id, None)?)?;
    Ok(())
}

pub fn html(model: &Model, id: &str, revision: Option<&str>) -> Result<String> {
    let mut scene = Scene::default();
    let root = model.shape(id)?;
    if let Ok(leaves) = model.leaves(id) {
        for leaf in leaves {
            let shape = model
                .shape(&leaf.reference)?
                .transformed(leaf.transform)
                .map_err(anyhow::Error::msg)?;
            scene.append(&shape, &leaf.path, &leaf.reference)?;
        }
    } else {
        scene.append(root, id, id)?
    }
    let data = json!({"vertices":scene.vertices,"indices":scene.indices,"bounds":root.bounds(),"faceIndices":scene.face_indices,"faces":scene.faces,"revision":revision});
    // Occurrence names are data in a script element. Escape HTML delimiters.
    let embedded = data.to_string().replace('<', "\\u003c");
    Ok(include_str!("viewer.html")
        .replace("VIEWER_SCRIPT", include_str!("viewer.js"))
        .replace("MODEL_NAME", id)
        .replace("MODEL_DATA", &embedded))
}
