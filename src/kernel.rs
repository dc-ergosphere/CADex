use cadrum::{DQuat, DVec3, Mesh, Solid, SurfaceKind, Tessellation};
use serde_json::{Value, json};

#[derive(Clone)]
pub struct Shape(pub Vec<Solid>);

pub type ProjectedLine = (bool, Vec<[f64; 2]>);

/// A filled right-hand thread about +Z with its crest centred on +X at z = 0.
pub(crate) fn helical_thread(
    major_radius: f64,
    minor_radius: f64,
    pitch: f64,
    length: f64,
    crest_width: f64,
    root_width: f64,
) -> anyhow::Result<Solid> {
    use std::ffi::{c_char, c_void};
    unsafe extern "C" {
        fn cadex_helical_thread(
            major_radius: f64,
            minor_radius: f64,
            pitch: f64,
            length: f64,
            crest_width: f64,
            root_width: f64,
            context: *mut c_void,
            append: unsafe extern "C" fn(*mut c_void, *const u8, usize),
            message: *mut c_char,
            capacity: usize,
        ) -> bool;
    }
    unsafe extern "C" fn append(ctx: *mut c_void, data: *const u8, size: usize) {
        // The native stream owns its bytes until this callback returns.
        unsafe {
            (*ctx.cast::<Vec<u8>>()).extend_from_slice(std::slice::from_raw_parts(data, size))
        };
    }
    let mut bytes = Vec::<u8>::new();
    let mut message = [0 as c_char; 256];
    let ok = unsafe {
        cadex_helical_thread(
            major_radius,
            minor_radius,
            pitch,
            length,
            crest_width,
            root_width,
            (&mut bytes as *mut Vec<u8>).cast(),
            append,
            message.as_mut_ptr(),
            message.len(),
        )
    };
    crate::integrity::native_result(ok, &message)?;
    let mut solids = Solid::read_brep(&mut &bytes[..])?;
    anyhow::ensure!(
        solids.len() == 1,
        "Expected one solid from the helical thread"
    );
    Ok(solids.remove(0))
}

/// Return the shortest axis-angle representation, retaining rotations too small
/// for `acos(w)` to resolve. The CAD kernel and the STEP reader use different
/// glam versions, both with quaternions stored as [x, y, z, w].
pub(crate) fn axis_angle([x, y, z, w]: [f64; 4]) -> Option<([f64; 3], f64)> {
    let sine = x.hypot(y).hypot(z);
    if sine == 0. {
        return None;
    }
    let sign = if w < 0. { -1. } else { 1. };
    Some((
        [sign * (x / sine), sign * (y / sine), sign * (z / sine)],
        2. * sine.atan2(w.abs()),
    ))
}

impl Shape {
    pub fn transformed(&self, m: [f64; 16]) -> Result<Self, String> {
        let x = DVec3::new(m[0], m[4], m[8]);
        let y = DVec3::new(m[1], m[5], m[9]);
        let z = DVec3::new(m[2], m[6], m[10]);
        if !m.iter().all(|v| v.is_finite())
            || (x.length() - 1.).abs() > 1e-8
            || (y.length() - 1.).abs() > 1e-8
            || (z.length() - 1.).abs() > 1e-8
            || x.cross(y).distance(z) > 1e-8
            || m[12..] != [0., 0., 0., 1.]
        {
            return Err("Expected a rigid right-handed transform".into());
        }
        let rotation = DQuat::from_mat3(&cadrum::DMat3::from_cols(x, y, z)).normalize();
        // A sub-microradian rotation of a distant solid can move it by
        // millimetres. Preserve it together with the matrix translation.
        let orientation = axis_angle(rotation.to_array());
        let translation = DVec3::new(m[3], m[7], m[11]);
        for coordinate in translation.to_array() {
            crate::parts::geometric_number(coordinate).map_err(|e| e.to_string())?;
        }
        let solids = self
            .0
            .iter()
            .cloned()
            .map(|solid| {
                let placed = if let Some((axis, angle)) = orientation {
                    solid.rotate(DVec3::ZERO, DVec3::from_array(axis), angle)
                } else {
                    solid
                };
                placed.translate(translation)
            })
            .collect();
        Ok(Self(solids))
    }

    pub fn compound(shapes: &[Shape]) -> Result<Self, String> {
        if shapes.is_empty() {
            return Err("Assembly contains no shapes".into());
        }
        Ok(Self(
            shapes.iter().flat_map(|s| s.0.iter().cloned()).collect(),
        ))
    }

    pub fn bounds(&self) -> [f64; 6] {
        let mut lo = DVec3::splat(f64::INFINITY);
        let mut hi = -lo;
        for solid in &self.0 {
            let [a, b] = solid.bounding_box();
            lo = lo.min(a);
            hi = hi.max(b);
        }
        [lo.x, lo.y, lo.z, hi.x, hi.y, hi.z]
    }

    pub fn volume(&self) -> f64 {
        self.0.iter().map(Solid::volume).sum()
    }

    pub fn common_volume(&self, other: &Self) -> Result<f64, String> {
        let mut total = 0.;
        for a in &self.0 {
            for b in &other.0 {
                let [al, ah] = a.bounding_box();
                let [bl, bh] = b.bounding_box();
                if ah.cmplt(bl).any() || bh.cmplt(al).any() {
                    continue;
                }
                let pieces = (a * b).build_vec().map_err(|e| e.to_string())?;
                total += pieces.iter().map(Solid::volume).sum::<f64>();
            }
        }
        Ok(total)
    }

    pub fn mesh(&self) -> Result<Mesh, String> {
        Solid::mesh(
            &self.0,
            Tessellation {
                deflection_linear: 0.025,
                deflection_angular: 0.12,
                relative_linear: false,
            },
        )
        .map_err(|e| e.to_string())
    }

    pub fn project(&self, view: &str) -> Result<Vec<ProjectedLine>, String> {
        let (direction, up) = match view {
            "top" => (DVec3::Z, DVec3::Y),
            "front" => (-DVec3::Y, DVec3::Z),
            "right" => (DVec3::X, DVec3::Z),
            "iso-front-right" | "iso-front-left" | "iso-rear-right" | "iso-rear-left" => {
                let x = if view.ends_with("right") { 1. } else { -1. };
                let y = if view.starts_with("iso-front") {
                    -1.
                } else {
                    1.
                };
                let direction = DVec3::new(x, y, 1.).normalize();
                let up = (DVec3::Z - direction * direction.z).normalize();
                (direction, up)
            }
            _ => return Err(format!("Unknown view {view}")),
        };
        crate::projection::project(self, direction, up)
    }

    pub fn measurements(&self) -> Value {
        let b = self.bounds();
        let cylinders:Vec<_>=self.0.iter().flat_map(Solid::iter_face).filter_map(|face|{
            let s=face.surface()?;
            match s.kind{
                SurfaceKind::Cylinder{radius}=>Some(json!({"diameter_mm":radius*2.,"axis":s.axis_z.to_array(),"point_on_axis_mm":s.origin.to_array()})),
                _=>None
            }
        }).collect();
        json!({"size_mm":[b[3]-b[0],b[4]-b[1],b[5]-b[2]], "bounds_mm":b,
            "volume_mm3":self.volume(),"area_mm2":self.0.iter().map(Solid::area).sum::<f64>(),
            "solids":self.0.len(),"cylindrical_faces":cylinders})
    }
}

pub(crate) fn triangle_faces(faces: &[u64], triangles: &[u64]) -> anyhow::Result<Vec<usize>> {
    use anyhow::{Context, ensure};
    use std::collections::HashMap;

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
