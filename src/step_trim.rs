//! Rebuild trim representations on an export copy when STEP readback fails.
use crate::{integrity, kernel::Shape};
use anyhow::{Context, Result, bail, ensure};
use cadrum::Solid;
use std::ffi::{CStr, c_char, c_void};

unsafe extern "C" {
    fn cadex_step_trim_copy(
        bytes: *const u8,
        len: usize,
        method: u8,
        output: *mut c_void,
        append: unsafe extern "C" fn(*mut c_void, *const u8, usize),
        message: *mut c_char,
        capacity: usize,
    ) -> bool;
}

#[derive(Clone, Copy, Debug)]
#[repr(u8)]
enum TrimMethod {
    ProjectAnalyticTrims,
    RebuildParameters,
    IntersectCylinders,
}

fn copy_with_refined_trims(solid: &Solid, method: TrimMethod) -> Result<Solid> {
    unsafe extern "C" fn append(ctx: *mut c_void, bytes: *const u8, len: usize) {
        // The foreign buffer remains live while we copy it into the Rust-owned vector.
        unsafe {
            (*ctx.cast::<Vec<u8>>()).extend_from_slice(std::slice::from_raw_parts(bytes, len))
        };
    }
    let mut src = Vec::new();
    Solid::write_brep([solid], &mut src)?;
    let mut out = Vec::<u8>::new();
    let mut message = [0 as c_char; 256];
    // The kernel owns a deserialized copy, all buffers live until it returns.
    let ok = unsafe {
        cadex_step_trim_copy(
            src.as_ptr(),
            src.len(),
            method as u8,
            (&mut out as *mut Vec<u8>).cast(),
            append,
            message.as_mut_ptr(),
            message.len(),
        )
    };
    if !ok {
        // C++ writes a bounded NUL-terminated explanation on failure.
        anyhow::bail!(
            "{}",
            unsafe { CStr::from_ptr(message.as_ptr()) }.to_string_lossy()
        );
    }
    let mut solids = Solid::read_brep(&mut &out[..])?;
    ensure!(
        solids.len() == 1,
        "Expected one solid after re-expressing its trims"
    );
    Ok(solids.remove(0))
}

fn verify(bytes: &[u8]) -> Result<()> {
    let solids = crate::step::read_solids(bytes)?;
    ensure!(solids.len() == 1, "Expected a single reopened part solid");
    integrity::validate(&solids[0])
}

pub(crate) fn write_part(solids: &[Solid]) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    crate::step::write_solids(solids, &mut bytes)?;
    // Analytic plane and circle boundaries do not need a spline or conic trim retry.
    // The assembled exchange still goes through the whole-file verification.
    let data = std::str::from_utf8(&bytes)?;
    if solids.len() != 1
        || !(data.contains("B_SPLINE_CURVE_WITH_KNOTS")
            || data.contains("ELLIPSE(")
            || data.contains("B_SPLINE_SURFACE_WITH_KNOTS"))
    {
        return Ok(bytes);
    }
    let Err(original) = verify(&bytes) else {
        return Ok(bytes);
    };
    integrity::validate(&solids[0]).context("Source solid failed validation")?;
    let source = Shape(vec![solids[0].clone()]);
    let mut failures = Vec::new();
    for method in [
        TrimMethod::ProjectAnalyticTrims,
        TrimMethod::RebuildParameters,
        TrimMethod::IntersectCylinders,
    ] {
        let retry = || -> Result<Vec<u8>> {
            let fixed = copy_with_refined_trims(&solids[0], method)?;
            integrity::validate(&fixed).context("Invalid trim representation")?;
            let mut next = Vec::new();
            crate::step::write_solids(std::slice::from_ref(&fixed), &mut next)?;
            let reopened = Shape(crate::step::read_solids(&next)?);
            crate::step::verify_shapes("trimmed part", &source, &reopened, None)?;
            Ok(next)
        };
        match retry() {
            Ok(next) => return Ok(next),
            Err(err) => failures.push(format!("{method:?}: {err:#}")),
        }
    }
    bail!(
        "Original STEP readback failed: {original:#}. {}",
        failures.join(". ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadrum::DVec3;
    use serde_json::json;

    #[test]
    fn export_copy_preserves_sleeve_geometry_color_and_tolerance() {
        let sleeve = crate::parts::build_part(&json!({
            "id":"sleeve", "features":[
                {"id":"turn","op":"cylinder","diameter":40,"length":120},
                {"id":"axial","op":"holes","diameter":18,"centers":[[0,0,0]]},
                {"id":"retainer","op":"holes","diameter":3,"centers":[[0,0,5]],"axis":[1,0,0]}
            ]
        }))
        .unwrap()
        .color("red");
        let copy = copy_with_refined_trims(&sleeve, TrimMethod::ProjectAnalyticTrims).unwrap();
        assert_eq!(copy.iter_face().count(), sleeve.iter_face().count());
        assert_eq!(copy.iter_edge().count(), sleeve.iter_edge().count());
        assert_eq!(
            copy.colormap().get(&copy.id()),
            sleeve.colormap().get(&sleeve.id())
        );
        assert!(copy.colormap().contains_key(&copy.id()));
        assert_eq!(
            integrity::topology_tolerance(&copy).unwrap(),
            integrity::topology_tolerance(&sleeve).unwrap()
        );
        for (before, after) in sleeve.iter_face().zip(copy.iter_face()) {
            let a = before.surface().unwrap();
            let b = after.surface().unwrap();
            assert_eq!(a.kind, b.kind);
            assert_eq!(a.origin, b.origin);
            assert_eq!(a.axis_z, b.axis_z);
        }
        assert!((sleeve.volume() - copy.volume()).abs() < 1e-5);
        assert!((sleeve.area() - copy.area()).abs() < 1e-5);
        let box_solid = Solid::cube(DVec3::ZERO, DVec3::ONE);
        assert!(copy_with_refined_trims(&box_solid, TrimMethod::ProjectAnalyticTrims).is_err());
    }
}
