use super::select;
use crate::integrity;
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::ffi::c_char;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NativeDirection {
    vertices: u64,
    edge_points: u64,
    face_points: u64,
    faces: u64,
    faces_without_grid_points: u64,
    maximum: f64,
    mean: f64,
    rms: f64,
    deflection: f64,
    source: [f64; 3],
    target: [f64; 3],
    worst_kind: u32,
    worst_index: u32,
}

unsafe extern "C" {
    fn cadex_surface_deviation(
        a: *const u8,
        a_size: usize,
        b: *const u8,
        b_size: usize,
        grid: u16,
        intervals: u16,
        result: *mut NativeDirection,
        message: *mut c_char,
        capacity: usize,
    ) -> bool;
}

#[derive(Serialize)]
struct Witness {
    kind: &'static str,
    source_ordinal: u32,
    source_mm: [f64; 3],
    target_mm: [f64; 3],
}

impl NativeDirection {
    fn report(self) -> Result<Value> {
        let samples = self.vertices + self.edge_points + self.face_points;
        ensure!(
            samples > 0
                && self.faces > 0
                && self.faces_without_grid_points <= self.faces
                && [self.maximum, self.mean, self.rms]
                    .into_iter()
                    .all(|n| n.is_finite() && n >= 0.)
                && self
                    .source
                    .into_iter()
                    .chain(self.target)
                    .all(f64::is_finite),
            "Invalid directed surface-deviation evidence"
        );
        let kind = match self.worst_kind {
            1 => "vertex",
            2 => "edge",
            3 => "face_interior",
            _ => anyhow::bail!("Missing deviation witness"),
        };
        let worst = Witness {
            kind,
            source_ordinal: self.worst_index,
            source_mm: self.source,
            target_mm: self.target,
        };
        Ok(
            json!({"samples":samples,"vertex_samples":self.vertices,"edge_samples":self.edge_points,
            "face_interior_samples":self.face_points,"faces":self.faces,"faces_without_grid_samples":self.faces_without_grid_points,
            "maximum_observed_mm":self.maximum,"mean_observed_mm":self.mean,"rms_observed_mm":self.rms,
            "distance_deflection_mm":self.deflection,"worst_sample":worst}),
        )
    }
}

pub fn deviation(
    before: &[u8],
    after: &[u8],
    object: &str,
    occurrence: Option<&str>,
    grid: u16,
    intervals: u16,
) -> Result<Value> {
    ensure!(
        grid > 0 && intervals > 0,
        "Both --face-grid and --edge-intervals must be positive"
    );
    let a = select(before, object, occurrence)?
        .context("The before revision must contain the selected part or leaf")?;
    let b = select(after, object, occurrence)?
        .context("The after revision must contain the selected part or leaf")?;
    let bytes_a = integrity::brep(&a.solid)?;
    let bytes_b = integrity::brep(&b.solid)?;
    let mut dirs = [NativeDirection::default(); 2];
    let mut error = [0 as c_char; 384];
    // The native reader owns its OCCT solids and fills exactly two C-layout
    // directed records. Both B-rep buffers live across the full call.
    let ok = unsafe {
        cadex_surface_deviation(
            bytes_a.as_ptr(),
            bytes_a.len(),
            bytes_b.as_ptr(),
            bytes_b.len(),
            grid,
            intervals,
            dirs.as_mut_ptr(),
            error.as_mut_ptr(),
            error.len(),
        )
    };
    integrity::native_result(ok, &error)?;
    Ok(
        json!({"format":"cadex-surface-deviation/1","object":object,"occurrence":occurrence,
        "coordinate_system":if occurrence.is_some() {"assembly"} else {"part"},
        "before_revision":format!("{:x}",Sha256::digest(before)),"after_revision":format!("{:x}",Sha256::digest(after)),
        "before_part":a.part,"after_part":b.part,"before_volume_mm3":a.solid.volume(),"after_volume_mm3":b.solid.volume(),
        "before_topology_tolerance_mm":integrity::topology_tolerance(&a.solid)?,
        "after_topology_tolerance_mm":integrity::topology_tolerance(&b.solid)?,
        "sampling":{"face_grid_per_axis":grid,"edge_parameter_intervals":intervals,
            "target":"nearest point on the union of trimmed target faces","global_upper_bound":false},
        "before_to_after":dirs[0].report()?,"after_to_before":dirs[1].report()?,
        "largest_observed_mm":dirs[0].maximum.max(dirs[1].maximum)}),
    )
}
