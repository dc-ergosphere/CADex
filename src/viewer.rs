use crate::{kernel::Shape, project::Model};
use anyhow::{Context, Result, ensure};
use cadrum::{DMat3, DVec3, Mesh};
use serde::Serialize;
use std::{
    collections::{HashMap, hash_map::Entry},
    fs::File,
    io::{self, BufWriter, Write},
    path::Path,
};

#[derive(Serialize)]
pub(crate) struct FaceRecord {
    pub(crate) occurrence: String,
    pub(crate) part: String,
    pub(crate) face_index: usize,
}

#[derive(Serialize)]
pub(crate) struct SceneEdge {
    pub(crate) occurrence: String,
    pub(crate) points: Vec<[f64; 3]>,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Scene {
    pub(crate) vertices: Vec<[f64; 3]>,
    pub(crate) normals: Vec<[f64; 3]>,
    pub(crate) indices: Vec<usize>,
    pub(crate) face_indices: Vec<usize>,
    pub(crate) faces: Vec<FaceRecord>,
    pub(crate) edges: Vec<SceneEdge>,
    pub(crate) bounds: [f64; 6],
}

struct DefinitionMesh {
    mesh: Mesh,
    face_indices: Vec<usize>,
    face_count: usize,
}

impl DefinitionMesh {
    fn new(shape: &Shape) -> Result<Self> {
        let mesh = shape.mesh().map_err(anyhow::Error::msg)?;
        ensure!(
            mesh.vertices.len() == mesh.normals.len()
                && mesh.indices.len() == 3 * mesh.face_ids.len(),
            "Incomplete tessellation"
        );
        let face_ids: Vec<_> = shape
            .0
            .iter()
            .flat_map(|s| s.iter_face().map(|f| f.id()))
            .collect();
        let face_indices = triangle_faces(&face_ids, &mesh.face_ids)?;
        Ok(Self {
            mesh,
            face_indices,
            face_count: face_ids.len(),
        })
    }
}

fn triangle_faces(faces: &[u64], triangles: &[u64]) -> Result<Vec<usize>> {
    // cadrum walks native faces in TopExp_Explorer order. Its pointer IDs
    // identify TShapes, so two located copies of one surface share an ID and
    // the same underlying Poly_Triangulation. Each copy contributes the same
    // number of triangles, in one contiguous block, even for adjacent copies.
    let mut counts: HashMap<u64, (usize, usize)> = HashMap::new();
    for &id in faces {
        counts.entry(id).or_default().0 += 1;
    }
    for id in triangles {
        counts.get_mut(id).context("Unknown tessellated face")?.1 += 1;
    }
    let mut ordinals = Vec::with_capacity(triangles.len());
    for (ordinal, id) in faces.iter().enumerate() {
        let (uses, total) = counts[id];
        ensure!(
            total % uses == 0,
            "Inconsistent triangle count for repeated face at ordinal {ordinal}"
        );
        let end = ordinals.len() + total / uses;
        ensure!(
            triangles
                .get(ordinals.len()..end)
                .is_some_and(|block| block.iter().all(|t| t == id)),
            "Tessellation does not follow the solid face order at ordinal {ordinal}"
        );
        ordinals.resize(end, ordinal);
    }
    ensure!(
        ordinals.len() == triangles.len(),
        "Incomplete mesh face map"
    );
    Ok(ordinals)
}

impl Scene {
    fn append(&mut self, geometry: &DefinitionMesh, path: &str, part: &str, transform: [f64; 16]) {
        let m = transform;
        let rotation = DMat3::from_cols(
            DVec3::new(m[0], m[4], m[8]),
            DVec3::new(m[1], m[5], m[9]),
            DVec3::new(m[2], m[6], m[10]),
        );
        let translation = DVec3::new(m[3], m[7], m[11]);
        let position = |p: &DVec3| (rotation * *p + translation).to_array();
        let mesh = &geometry.mesh;
        let vertex_offset = self.vertices.len();
        self.vertices.extend(mesh.vertices.iter().map(position));
        self.normals
            .extend(mesh.normals.iter().map(|n| (rotation * *n).to_array()));
        self.indices
            .extend(mesh.indices.iter().map(|i| i + vertex_offset));
        let face_offset = self.faces.len();
        self.face_indices
            .extend(geometry.face_indices.iter().map(|i| i + face_offset));
        self.faces
            .extend((0..geometry.face_count).map(|face_index| FaceRecord {
                occurrence: path.to_owned(),
                part: part.to_owned(),
                face_index,
            }));
        // The kernel samples each distinct topological edge on its original
        // curve. NaNs separate adjacent polylines in the native mesh.
        self.edges.extend(
            mesh.edges
                .split(|p| p.is_nan())
                .filter(|line| line.len() >= 2)
                .map(|line| SceneEdge {
                    occurrence: path.to_owned(),
                    points: line.iter().map(position).collect(),
                }),
        );
    }
}

/// World-space geometry for both interactive and offscreen views. Repeated
/// occurrences share the tessellation and face ordinals of their definition.
pub(crate) fn scene(model: &Model, id: &str) -> Result<Scene> {
    let root = model.shape(id)?;
    let mut scene = Scene {
        bounds: root.bounds(),
        ..Scene::default()
    };
    if let Ok(leaves) = model.leaves(id) {
        let mut meshes = HashMap::new();
        for leaf in leaves {
            let mesh = match meshes.entry(leaf.reference.as_str()) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => {
                    entry.insert(DefinitionMesh::new(model.shape(&leaf.reference)?)?)
                }
            };
            scene.append(mesh, &leaf.path, &leaf.reference, leaf.transform);
        }
    } else {
        let identity = [
            1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
        ];
        scene.append(&DefinitionMesh::new(root)?, id, id, identity);
    }
    ensure!(
        scene.face_indices.iter().all(|&i| i < scene.faces.len())
            && scene.indices.iter().all(|&i| i < scene.vertices.len()),
        "Viewer scene index out of bounds"
    );
    Ok(scene)
}

#[derive(Serialize)]
struct SceneDocument<'a> {
    #[serde(flatten)]
    scene: &'a Scene,
    revision: Option<&'a str>,
}

// Part and occurrence names can contain closing script tags. Escape '<' while
// streaming JSON, so a second copy of the whole scene is never needed.
struct ScriptFormatter;
impl serde_json::ser::Formatter for ScriptFormatter {
    fn write_string_fragment<W: Write + ?Sized>(
        &mut self,
        w: &mut W,
        fragment: &str,
    ) -> io::Result<()> {
        let mut portions = fragment.split('<');
        w.write_all(portions.next().unwrap_or("").as_bytes())?;
        for portion in portions {
            w.write_all(b"\\u003c")?;
            w.write_all(portion.as_bytes())?;
        }
        Ok(())
    }
}

fn write_html(scene: &Scene, id: &str, revision: Option<&str>, mut out: impl Write) -> Result<()> {
    let (before, after) = include_str!("viewer.html")
        .split_once("MODEL_DATA")
        .context("Missing viewer scene placeholder")?;
    let expand = |template: &str| {
        template
            .replace("VIEWER_SCRIPT", include_str!("viewer.js"))
            .replace("MODEL_NAME", id)
    };
    out.write_all(expand(before).as_bytes())?;
    SceneDocument { scene, revision }.serialize(&mut serde_json::Serializer::with_formatter(
        &mut out,
        ScriptFormatter,
    ))?;
    out.write_all(expand(after).as_bytes())?;
    out.flush()?;
    Ok(())
}

pub fn write(model: &Model, id: &str, path: &Path) -> Result<()> {
    let scene = scene(model, id)?;
    write_html(&scene, id, None, BufWriter::new(File::create(path)?))
}

pub fn html(model: &Model, id: &str, revision: Option<&str>) -> Result<String> {
    let mut bytes = vec![];
    write_html(&scene(model, id)?, id, revision, &mut bytes)?;
    Ok(String::from_utf8(bytes)?)
}
