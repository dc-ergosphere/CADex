//! Validate an owned B-rep without relying on the private ABI of cadrum::Solid.
use anyhow::{Result, bail, ensure};
use cadrum::Solid;
use std::ffi::{CStr, c_char, c_void};

unsafe extern "C" {
    fn cadex_exchange_properties(
        bytes: *const u8,
        length: usize,
        result: *mut f64,
        message: *mut c_char,
        capacity: usize,
    ) -> bool;
    fn cadex_optimal_bounds(
        bytes: *const u8,
        length: usize,
        bounds: *mut f64,
        message: *mut c_char,
        capacity: usize,
    ) -> bool;
    fn cadex_topology_tolerance(
        bytes: *const u8,
        length: usize,
        tolerance: *mut f64,
        message: *mut c_char,
        capacity: usize,
    ) -> bool;
    fn cadex_check_brep(
        bytes: *const u8,
        length: usize,
        message: *mut c_char,
        capacity: usize,
    ) -> bool;
    fn cadex_distance(
        a: *const u8,
        a_len: usize,
        b: *const u8,
        b_len: usize,
        result: *mut f64,
        message: *mut c_char,
        capacity: usize,
    ) -> bool;
    fn cadex_vertices(
        bytes: *const u8,
        length: usize,
        output: *mut c_void,
        append: unsafe extern "C" fn(*mut c_void, f64, f64, f64),
        message: *mut c_char,
        capacity: usize,
    ) -> bool;
}

pub(crate) fn exchange_properties(solid: &Solid) -> Result<(f64, f64, cadrum::DVec3)> {
    let bytes = brep(solid)?;
    let mut result = [f64::NAN; 5];
    let mut message = [0 as c_char; 256];
    let ok = unsafe {
        cadex_exchange_properties(
            bytes.as_ptr(),
            bytes.len(),
            result.as_mut_ptr(),
            message.as_mut_ptr(),
            message.len(),
        )
    };
    native_result(ok, &message)?;
    ensure!(
        result.iter().all(|v| v.is_finite()),
        "Non-finite STEP comparison properties"
    );
    let [volume, area, x, y, z] = result;
    Ok((volume, area, cadrum::DVec3::new(x, y, z)))
}

/// Non-triangulated OCCT extrema, without adding the body's topological tolerances.
pub(crate) fn optimal_bounds(solid: &Solid) -> Result<[cadrum::DVec3; 2]> {
    optimal_bounds_from_brep(&brep(solid)?)
}

pub(crate) fn optimal_bounds_from_brep(bytes: &[u8]) -> Result<[cadrum::DVec3; 2]> {
    let mut bounds = [f64::NAN; 6];
    let mut message = [0 as c_char; 256];
    // OCCT writes exactly six coordinates and a bounded error message.
    let ok = unsafe {
        cadex_optimal_bounds(
            bytes.as_ptr(),
            bytes.len(),
            bounds.as_mut_ptr(),
            message.as_mut_ptr(),
            message.len(),
        )
    };
    native_result(ok, &message)?;
    ensure!(bounds.iter().all(|n| n.is_finite()), "Nonfinite CAD bounds");
    let [x, y, z, xx, yy, zz] = bounds;
    Ok([cadrum::DVec3::new(x, y, z), cadrum::DVec3::new(xx, yy, zz)])
}

pub(crate) fn topology_tolerance(solid: &Solid) -> Result<f64> {
    let bytes = brep(solid)?;
    let mut tolerance = f64::NAN;
    let mut message = [0 as c_char; 256];
    // The input bytes and both output buffers remain live for this call.
    let ok = unsafe {
        cadex_topology_tolerance(
            bytes.as_ptr(),
            bytes.len(),
            &mut tolerance,
            message.as_mut_ptr(),
            message.len(),
        )
    };
    native_result(ok, &message)?;
    ensure!(
        tolerance.is_finite() && tolerance >= 0.,
        "Invalid B-rep tolerance"
    );
    Ok(tolerance)
}

pub(crate) fn brep(solid: &Solid) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    Solid::write_brep([solid], &mut bytes)?;
    Ok(bytes)
}

pub(crate) fn native_result(ok: bool, message: &[c_char]) -> Result<()> {
    if !ok {
        // The caller initializes the buffer to zeros and run_occt writes with snprintf.
        let error = unsafe { CStr::from_ptr(message.as_ptr()) };
        bail!("{}", error.to_string_lossy());
    }
    Ok(())
}

pub fn validate(solid: &Solid) -> Result<()> {
    let bytes = brep(solid)?;
    let mut message = [0 as c_char; 256];
    // Both buffers live throughout the call. C++ writes a bounded, NUL-terminated string on failure.
    let ok = unsafe {
        cadex_check_brep(
            bytes.as_ptr(),
            bytes.len(),
            message.as_mut_ptr(),
            message.len(),
        )
    };
    native_result(ok, &message)
}

pub(crate) fn vertices(solid: &Solid) -> Result<Vec<[f64; 3]>> {
    unsafe extern "C" fn append(output: *mut c_void, x: f64, y: f64, z: f64) {
        // The caller keeps the uniquely borrowed vector alive through the synchronous C call.
        unsafe { &mut *output.cast::<Vec<[f64; 3]>>() }.push([x, y, z]);
    }
    let bytes = brep(solid)?;
    let mut points = Vec::<[f64; 3]>::new();
    let mut message = [0 as c_char; 256];
    // No pointer is retained by the kernel after this call returns.
    let ok = unsafe {
        cadex_vertices(
            bytes.as_ptr(),
            bytes.len(),
            (&mut points as *mut Vec<_>).cast(),
            append,
            message.as_mut_ptr(),
            message.len(),
        )
    };
    native_result(ok, &message)?;
    ensure!(
        points.iter().flatten().all(|n| n.is_finite()),
        "Invalid B-rep vertex"
    );
    points.sort_unstable_by(|a, b| a.partial_cmp(b).unwrap());
    points.dedup();
    Ok(points)
}

pub fn clearance(a: &Solid, b: &Solid) -> Result<(f64, [f64; 3], [f64; 3])> {
    let (a, b) = (brep(a)?, brep(b)?);
    let mut out = [f64::NAN; 7];
    let mut message = [0 as c_char; 256];
    // Input buffers and the seven output doubles remain live across the C call.
    let ok = unsafe {
        cadex_distance(
            a.as_ptr(),
            a.len(),
            b.as_ptr(),
            b.len(),
            out.as_mut_ptr(),
            message.as_mut_ptr(),
            message.len(),
        )
    };
    native_result(ok, &message)?;
    ensure!(
        out.iter().all(|x| x.is_finite()) && out[0] >= 0.,
        "Invalid distance result"
    );
    Ok((out[0], [out[1], out[2], out[3]], [out[4], out[5], out[6]]))
}
