//! Material and void along a finite world-space probe through two installed solids.
use crate::{inspection, integrity, project::Model};
use anyhow::{Context, Result, ensure};
use cadrum::{DVec3, Solid};
use serde_json::{Value, json};
use std::ffi::{c_char, c_void};

// OCCT's Precision::Confusion(), used by the intersector and point classifier.
const RESOLUTION_MM: f64 = 1e-7;

unsafe extern "C" {
    fn cadex_material_line(
        bytes: *const u8,
        size: usize,
        from: *const f64,
        to: *const f64,
        output: *mut c_void,
        append: unsafe extern "C" fn(*mut c_void, f64, f64),
        message: *mut c_char,
        capacity: usize,
    ) -> bool;
}

fn occupied(solid: &Solid, from: &[f64; 3], to: &[f64; 3]) -> Result<Vec<[f64; 2]>> {
    unsafe extern "C" fn append(output: *mut c_void, start: f64, end: f64) {
        // The caller lends an exclusive Vec for the duration of this synchronous call.
        unsafe { &mut *output.cast::<Vec<[f64; 2]>>() }.push([start, end]);
    }
    let bytes = integrity::brep(solid)?;
    let mut result = Vec::new();
    let mut message = [0 as c_char; 256];
    let ok = unsafe {
        cadex_material_line(
            bytes.as_ptr(),
            bytes.len(),
            from.as_ptr(),
            to.as_ptr(),
            (&mut result as *mut Vec<[f64; 2]>).cast(),
            append,
            message.as_mut_ptr(),
            message.len(),
        )
    };
    integrity::native_result(ok, &message)?;
    Ok(result)
}

/// Report exact B-rep crossings at the specified line. A gap here is an axial
/// intercept, not the shortest 3D distance or a guarantee elsewhere in the part.
pub fn inspect(
    model: &Model,
    assembly: &str,
    paths: [&str; 2],
    from: [f64; 3],
    to: [f64; 3],
) -> Result<Value> {
    let length = DVec3::from(from).distance(DVec3::from(to));
    ensure!(
        length.is_finite() && length > RESOLUTION_MM,
        "Expected two distinct finite probe points"
    );
    ensure!(
        paths[0] != paths[1],
        "Select two distinct installed leaf occurrences"
    );
    let probe = |path: &str| -> Result<Vec<[f64; 2]>> {
        let (_, shape) = inspection::occurrence(model, assembly, path)?;
        let [solid] = shape.0.as_slice() else {
            anyhow::bail!("Expected one solid at {path}")
        };
        occupied(solid, &from, &to).with_context(|| format!("Probing {path}"))
    };
    let bodies = [probe(paths[0])?, probe(paths[1])?];
    let mut stations = vec![0., length];
    stations.extend(bodies.iter().flatten().flatten().copied());
    stations.sort_by(f64::total_cmp);
    stations.dedup_by(|later, earlier| (*later - *earlier).abs() <= RESOLUTION_MM);
    // Preserve the exact end station if it coincides within tolerance with a crossing.
    *stations.last_mut().unwrap() = length;
    let mut rows = Vec::new();
    let mut index = [0usize; 2];
    let mut overlap = 0.;
    for limits in stations.windows(2) {
        let mid = (limits[0] + limits[1]) * 0.5;
        let mut owners = Vec::new();
        for i in 0..2 {
            let intervals = &bodies[i];
            while index[i] < intervals.len() && intervals[index[i]][1] < mid {
                index[i] += 1;
            }
            if intervals
                .get(index[i])
                .is_some_and(|pair| pair[0] < mid && mid < pair[1])
            {
                owners.push(paths[i]);
            }
        }
        let width = limits[1] - limits[0];
        if owners.len() == 2 {
            overlap += width;
        }
        rows.push(
            json!({"from_mm":limits[0], "to_mm":limits[1], "length_mm":width, "material":owners}),
        );
    }
    Ok(
        json!({"assembly":assembly,"occurrences":paths,"from_mm":from,"to_mm":to,
        "length_mm":length,"resolution_mm":RESOLUTION_MM,"intervals":rows,"overlap_along_line_mm":overlap}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Project;

    #[test]
    fn identifies_shared_material_in_placed_solids_and_rejects_ambiguous_probes() {
        let p: Project = serde_json::from_value(json!({
            "format":"cadex/1","units":"mm",
            "parts":[{"id":"block","features":[{"id":"blank","op":"box","size":[4,3,3]}]}],
            "assemblies":[{"id":"pair","instances":[{"id":"a","ref":"block"},
                {"id":"b","ref":"block","translation":[3,0,0]}]}]
        }))
        .unwrap();
        let model = Model::build(&p).unwrap();
        let sample = |from, to| inspect(&model, "pair", ["a", "b"], from, to);
        let r = sample([-1., 1., 1.], [8., 1., 1.]).unwrap();
        let widths: Vec<_> = r["intervals"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["length_mm"].as_f64().unwrap())
            .collect();
        assert_eq!(widths, [1., 3., 1., 3., 1.]);
        assert_eq!(r["intervals"][2]["material"], json!(["a", "b"]));
        assert_eq!(r["overlap_along_line_mm"], 1.);
        let reversed = sample([3.8, 1., 1.], [3.2, 1., 1.]).unwrap();
        assert!((reversed["overlap_along_line_mm"].as_f64().unwrap() - 0.6).abs() < 1e-8);
        assert!(sample([1., 0., 1.], [2., 0., 1.]).is_err());
        assert!(sample([0., 0., 0.], [0., 0., 0.]).is_err());
    }
}
