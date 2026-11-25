//! Inspect an imported B-rep and opt in to a bounded cylindrical-trim correction.
use crate::{integrity, project::Project, step, step_import::records};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use cadrum::Solid;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    ffi::{c_char, c_void},
    fs,
    path::Path,
};

#[repr(C)]
#[derive(Clone, Copy)]
struct Event {
    edge: i32,
    face: i32,
    surface: i32,
    operation: i32,
    tolerance: f64,
    initial_error: f64,
    final_error: f64,
    drift_bound: f64,
}
impl Event {
    fn json(&self) -> Value {
        let surface = [
            "plane",
            "cylinder",
            "cone",
            "sphere",
            "torus",
            "bezier",
            "bspline",
            "revolution",
            "extrusion",
            "offset",
        ];
        let distance = |x: f64| (x.is_finite() && x >= 0.0).then_some(x);
        json!({"edge":self.edge,"face":self.face,
            "support":surface.get(self.surface as usize).copied().unwrap_or("other"),
            "action":match self.operation { 1=>"refitted_uv",2=>"refitted_cylinder_intersection",-1=>"unmeasurable",_=>"outside_tolerance"},
            "edge_tolerance_mm":self.tolerance,"initial_curve_to_trim_mm":distance(self.initial_error),
            "final_curve_to_trim_mm":distance(self.final_error),"edge_control_bound_mm":self.drift_bound})
    }
}

unsafe extern "C" {
    fn cadex_topology_issues(
        bytes: *const u8,
        len: usize,
        ctx: *mut c_void,
        report: unsafe extern "C" fn(*mut c_void, i32, i32, i32, i32, *const c_char),
        message: *mut c_char,
        cap: usize,
    ) -> bool;
    fn cadex_repair_analysis(
        bytes: *const u8,
        len: usize,
        repair: bool,
        cap: f64,
        ctx: *mut c_void,
        report: unsafe extern "C" fn(*mut c_void, *const Event),
        write: unsafe extern "C" fn(*mut c_void, *const u8, usize),
        message: *mut c_char,
        capacity: usize,
    ) -> bool;
    fn cadex_repair_continuity(
        bytes: *const u8,
        len: usize,
        message: *mut c_char,
        capacity: usize,
    ) -> bool;
    fn cadex_repair_sample(
        a: *const u8,
        alen: usize,
        b: *const u8,
        blen: usize,
        corrected: *const u8,
        clen: usize,
        cap: f64,
        metrics: *mut f64,
        message: *mut c_char,
        capacity: usize,
    ) -> bool;
}

fn topology_issues(bytes: &[u8]) -> Result<Vec<Value>> {
    unsafe extern "C" fn row(
        ctx: *mut c_void,
        kind: i32,
        index: i32,
        ct: i32,
        ci: i32,
        name: *const c_char,
    ) {
        const TYPES: [&str; 8] = [
            "compound",
            "compsolid",
            "solid",
            "shell",
            "face",
            "wire",
            "edge",
            "vertex",
        ];
        let label = |k: i32| TYPES.get(k as usize).copied().unwrap_or("other");
        // OCCT owns the message only for this synchronous callback.
        let reason = unsafe { std::ffi::CStr::from_ptr(name) }.to_string_lossy();
        unsafe {
            (*ctx.cast::<Vec<Value>>()).push(json!({"type":label(kind),"index":index,"context_type":label(ct),"context_index":ci,"status":reason.trim()}))
        };
    }
    let mut result = Vec::new();
    let mut message = [0 as c_char; 512];
    let ok = unsafe {
        cadex_topology_issues(
            bytes.as_ptr(),
            bytes.len(),
            (&mut result as *mut Vec<Value>).cast(),
            row,
            message.as_mut_ptr(),
            message.len(),
        )
    };
    integrity::native_result(ok, &message)?;
    Ok(result)
}

#[derive(Default)]
struct Analysis {
    events: Vec<Event>,
    brep: Vec<u8>,
}

fn analysis(bytes: &[u8], cap: Option<f64>) -> Result<Analysis> {
    unsafe extern "C" fn event(ctx: *mut c_void, e: *const Event) {
        // The synchronous observer copies one record while the kernel owns it.
        unsafe { (*ctx.cast::<Analysis>()).events.push(*e) };
    }
    unsafe extern "C" fn write(ctx: *mut c_void, data: *const u8, len: usize) {
        unsafe {
            (*ctx.cast::<Analysis>())
                .brep
                .extend_from_slice(std::slice::from_raw_parts(data, len))
        };
    }
    let mut result = Analysis::default();
    let mut message = [0 as c_char; 512];
    let ok = unsafe {
        cadex_repair_analysis(
            bytes.as_ptr(),
            bytes.len(),
            cap.is_some(),
            cap.unwrap_or(0.),
            (&mut result as *mut Analysis).cast(),
            event,
            write,
            message.as_mut_ptr(),
            message.len(),
        )
    };
    integrity::native_result(ok, &message)?;
    Ok(result)
}

fn boolean_continuity(bytes: &[u8]) -> Result<()> {
    let mut message = [0 as c_char; 512];
    let ok = unsafe {
        cadex_repair_continuity(
            bytes.as_ptr(),
            bytes.len(),
            message.as_mut_ptr(),
            message.len(),
        )
    };
    integrity::native_result(ok, &message)
}

fn comparison(a: &[u8], b: &[u8], corrected: &[u8], cap: f64) -> Result<(Value, f64)> {
    let mut data = [0.; 5];
    let mut message = [0 as c_char; 512];
    let ok = unsafe {
        cadex_repair_sample(
            a.as_ptr(),
            a.len(),
            b.as_ptr(),
            b.len(),
            corrected.as_ptr(),
            corrected.len(),
            cap,
            data.as_mut_ptr(),
            message.as_mut_ptr(),
            message.len(),
        )
    };
    integrity::native_result(ok, &message)?;
    ensure!(
        data.iter().all(|x| x.is_finite()) && data[0] > 0. && data[2] > 0.,
        "Incomplete surface sampling"
    );
    Ok((
        json!({"source_to_reopened":{"samples":data[0] as u64,"maximum_mm":data[1]},
        "reopened_to_source":{"samples":data[2] as u64,"maximum_mm":data[3]},
        "method":"Distances to corresponding trimmed faces at 17 parameter samples of each edge and each face trim, plus interior points from a 5 by 5 UV grid"}),
        data[4],
    ))
}

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn quantities(shape: &Solid) -> Result<Value> {
    let bounds = integrity::optimal_bounds(shape)?;
    Ok(json!({"volume_mm3":shape.volume(),"area_mm2":shape.area(),
        "bounds_mm":bounds.map(|p|p.to_array()),"faces":shape.iter_face().count(),
        "edges":shape.iter_edge().count(),"distinct_vertex_positions":integrity::vertices(shape)?.len(),
        "maximum_topology_tolerance_mm":integrity::topology_tolerance(shape)?}))
}

/// Report kernel validity independently from the availability of trim evidence.
pub fn diagnose(source: &[u8]) -> Result<Value> {
    let solids = step::read_solids(source)?;
    ensure!(!solids.is_empty(), "STEP contains no solids");
    let mut rows = Vec::with_capacity(solids.len());
    for (i, solid) in solids.iter().enumerate() {
        let error = integrity::validate(solid).err().map(|e| format!("{e:#}"));
        let bytes = integrity::brep(solid)?;
        let continuity_error = boolean_continuity(&bytes).err().map(|e| format!("{e:#}"));
        let topology = if error.is_some() {
            topology_issues(&bytes)?
        } else {
            Vec::new()
        };
        let (trims, warning) = match analysis(&bytes, None) {
            Ok(a) => (a.events.iter().map(Event::json).collect::<Vec<_>>(), None),
            Err(e) => (Vec::new(), Some(format!("{e:#}"))),
        };
        rows.push(json!({
            "solid": i + 1, "valid": error.is_none(), "validation_error": error,
            "measurements": quantities(solid).ok(), "topology_issues": topology,
            "trim_issues": trims, "trim_diagnostic_error": warning,"boolean_continuity_ok":continuity_error.is_none(),"boolean_continuity_error":continuity_error
        }));
    }
    Ok(
        json!({"format":"cadex/step-diagnosis/1","source_sha256":hash(source),"source_bytes":source.len(),
        "valid":rows.iter().all(|r|r["valid"]==true),"solid_count":rows.len(),"solids":rows}),
    )
}

// Reject non-solid product contents that a new geometry-only STEP file would omit.
fn single_part(source: &[u8]) -> Result<()> {
    let text = records::clean(source)?;
    let f = records::File::parse(&text)?;
    ensure!(
        f.of("PRODUCT").len() == 1
            && f.of("MANIFOLD_SOLID_BREP").len() == 1
            && f.of("ADVANCED_BREP_SHAPE_REPRESENTATION").len() == 1
            && f.of("SHAPE_DEFINITION_REPRESENTATION").len() == 1
            && f.of("NEXT_ASSEMBLY_USAGE_OCCURRENCE").len() == 0,
        "Trim correction supports one manifold solid in one part representation"
    );
    for kind in [
        "SHELL_BASED_SURFACE_MODEL",
        "GEOMETRIC_CURVE_SET",
        "GEOMETRIC_SET",
        "TESSELLATED_SHAPE_REPRESENTATION",
        "BREP_WITH_VOIDS",
        "SHAPE_REPRESENTATION_RELATIONSHIP",
        "MANIFOLD_SURFACE_SHAPE_REPRESENTATION",
    ] {
        ensure!(
            f.of(kind).len() == 0,
            "Unsupported additional STEP geometry {kind}"
        );
    }
    let rep = f.get(f.of("ADVANCED_BREP_SHAPE_REPRESENTATION").next().unwrap())?;
    let args = rep.args(rep.kind)?;
    let list = records::list(args.get(1).context("Missing representation items")?)?;
    let mut solids = 0;
    for item in list {
        match f.get(records::id(item)?)?.kind {
            "MANIFOLD_SOLID_BREP" => solids += 1,
            "AXIS2_PLACEMENT_3D" => {}
            other => anyhow::bail!("Unsupported additional representation item {other}"),
        }
    }
    ensure!(
        solids == 1,
        "Expected a single solid item in the part representation"
    );
    Ok(())
}

/// Source bytes are supplied by the caller and never mutated. The returned
/// evidence distinguishes pre-serialization curve bounds from readback samples.
pub struct Repair {
    pub step: Vec<u8>,
    pub report: Value,
}

pub fn repair(source: &[u8], cap_mm: f64) -> Result<Repair> {
    ensure!(
        cap_mm.is_finite() && cap_mm >= 0.,
        "Maximum deviation must be finite and nonnegative"
    );
    let solids = step::read_solids(source)?;
    ensure!(!solids.is_empty(), "STEP contains no solids");
    let valid = solids.iter().all(|s| integrity::validate(s).is_ok());
    let (output, mut report) = if valid {
        for solid in &solids {
            boolean_continuity(&integrity::brep(solid)?).context(
                "Source fails Boolean continuity and has no supported B-rep trim defect",
            )?;
        }
        (
            source.to_vec(),
            json!({"action":"source_already_valid","continuous_3d_edge_control_bound_mm":0.0,
            "geometry_evidence":"Identical STEP bytes","solid_count":solids.len()}),
        )
    } else {
        ensure!(solids.len() == 1, "Correction supports only one solid");
        single_part(source)?;
        let solid = &solids[0];
        let bytes = integrity::brep(solid)?;
        let audit = analysis(&bytes, Some(cap_mm))?;
        let changes: Vec<_> = audit.events.iter().filter(|e| e.operation > 0).collect();
        ensure!(
            !changes.is_empty(),
            "No supported cylindrical trim correction"
        );
        let corrected = Solid::read_brep(&mut audit.brep.as_slice())?;
        ensure!(
            corrected.len() == 1,
            "Correction changed the number of solids"
        );
        integrity::validate(&corrected[0])
            .context("Corrected in-memory solid failed strict validation")?;
        boolean_continuity(&audit.brep).context("Corrected in-memory Boolean continuity")?;
        let mut output = Vec::new();
        step::write_solids(&corrected, &mut output)?;
        let read = step::read_solids(&output)?;
        ensure!(
            read.len() == 1,
            "Reopened STEP changed the number of solids"
        );
        integrity::validate(&read[0]).context("Reopened repair failed strict validation")?;
        let read_brep = integrity::brep(&read[0])?;
        boolean_continuity(&read_brep).context("Reopened STEP Boolean continuity")?;
        let (measured, exchange_bound) = comparison(&bytes, &read_brep, &audit.brep, cap_mm)?;
        let before = quantities(solid)?;
        let after = quantities(&read[0])?;
        let max = changes
            .iter()
            .map(|e| e.drift_bound)
            .fold(0.0_f64, f64::max);
        let combined = max + exchange_bound;
        ensure!(
            combined <= cap_mm,
            "Combined 3D curve drift and STEP translation exceed drift cap"
        );
        let edges = changes
            .iter()
            .filter(|e| e.operation == 2)
            .map(|e| e.edge)
            .collect::<BTreeSet<_>>();
        let volume_change = read[0].volume() - solid.volume();
        ensure!(
            volume_change.abs() <= cap_mm * solid.area(),
            "Volume change exceeds cap times original surface area"
        );
        let extents = integrity::optimal_bounds(solid)?
            .iter()
            .zip(integrity::optimal_bounds(&read[0])?)
            .map(|(a, b)| (*a - b).abs().max_element())
            .fold(0.0_f64, f64::max);
        ensure!(extents <= cap_mm, "Solid extents exceed drift cap");
        let rows = changes.iter().map(|e| e.json()).collect::<Vec<_>>();
        (
            output,
            json!({"action":"corrected_cylindrical_trims","solid_count":1,"source_valid":false,
            "reopened_valid":true,"source_measurements":before,"reopened_measurements":after,
            "volume_change_mm3":volume_change,"maximum_extent_change_mm":extents,
            "analytic_supports":"Ordered planes and cylinders matched by world position, direction and radius on STEP readback",
            "local_tolerances":"Compared each face, edge and vertex on STEP readback","tolerance_comparison_roundoff":{"absolute_mm":1e-13,"relative":1e-9,"rule":"maximum of absolute and relative allowances"},
            "continuous_3d_edge_control_bound_mm":combined,"pre_serialization_edge_bound_mm":max,"step_translation_edge_bound_mm":exchange_bound,"control_bound_scope":"Paired 3D curve positions. Cubic control hull before STEP translation, plus line, circular sweep or rational Bezier span bounds on readback. Numerical bounds with floating-point padding.",
            "changed_3d_edges":edges,"uv_only_relations":changes.iter().filter(|e|e.operation==1).count(),
            "changes":rows,"sampled_surface_deviation":measured}),
        )
    };
    report["format"] = json!("cadex/step-repair/1");
    report["cadex_version"] = json!(env!("CARGO_PKG_VERSION"));
    report["kernel"] = json!("OCCT 8.0.1");
    report["boolean_continuity_ok"] = json!(true);
    report["source_sha256"] = json!(hash(source));
    report["source_bytes"] = json!(source.len());
    report["repaired_sha256"] = json!(hash(&output));
    report["repaired_bytes"] = json!(output.len());
    report["max_deviation_mm"] = json!(cap_mm);
    Ok(Repair {
        step: output,
        report,
    })
}

#[cfg(windows)]
fn publish_directory(stage: &Path, dest: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileW(existing: *const u16, new: *const u16) -> i32;
    }
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let destination = parent
        .canonicalize()?
        .join(dest.file_name().ok_or(std::io::ErrorKind::InvalidInput)?);
    let wide = |p: &Path| -> std::io::Result<Vec<u16>> {
        let mut raw = p.as_os_str().encode_wide().collect::<Vec<_>>();
        if raw.contains(&0) {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
        raw.push(0);
        Ok(raw)
    };
    let old = wide(&stage.canonicalize()?)?;
    let new = wide(&destination)?;
    // MoveFileW on the same volume atomically renames and fails if the
    // destination exists. Both NUL-terminated buffers live across the call.
    if unsafe { MoveFileW(old.as_ptr(), new.as_ptr()) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}
#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
fn publish_directory(stage: &Path, dest: &Path) -> std::io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    Ok(renameat_with(
        CWD,
        stage,
        CWD,
        dest,
        RenameFlags::NOREPLACE,
    )?)
}
#[cfg(not(any(
    windows,
    target_os = "linux",
    target_os = "android",
    target_vendor = "apple"
)))]
fn publish_directory(_stage: &Path, _dest: &Path) -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "No atomic no-replace directory rename on this platform",
    ))
}

/// Evaluate before creating the destination. Exclusive directory creation
/// prevents replacing any existing file/directory/path alias.
pub fn write_bundle(input: &Path, dest: &Path, cap: f64) -> Result<Value> {
    ensure!(!dest.try_exists()?, "Choose a new repair directory");
    let source = fs::read(input)?;
    let mut repaired = repair(&source, cap)?;
    repaired.report["source_path"] = json!(fs::canonicalize(input)?);
    repaired.report["artifacts"] =
        json!({"original":"source.step","checked_copy":"repaired.step","report":"repair.json"});
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let staging = tempfile::tempdir_in(parent)?;
    for (name, bytes) in [
        ("source.step", &source),
        ("repaired.step", &repaired.step),
        ("repair.json", &serde_json::to_vec_pretty(&repaired.report)?),
    ] {
        fs::write(staging.path().join(name), bytes)?;
    }
    publish_directory(staging.path(), dest).context("Publishing to a new repair directory")?;
    Ok(repaired.report)
}

/// Cross-check repair provenance when rebuilding an edited or shared project.
pub(crate) fn verify_embedded_assets(project: &Project) -> Result<()> {
    let mut verified = BTreeSet::new();
    for spec in project.parts.iter().chain(&project.assemblies) {
        let import = &spec["step_import"];
        let Some(report) = import.get("repair") else {
            continue;
        };
        ensure!(
            report["format"] == "cadex/step-repair/1",
            "Unknown STEP repair report format"
        );
        for (key, sha) in [
            ("source_asset", "source_sha256"),
            ("step_asset", "repaired_sha256"),
        ] {
            let digest = import[key]
                .as_str()
                .with_context(|| format!("Missing {key} in STEP repair provenance"))?;
            ensure!(
                report[sha] == digest,
                "STEP repair report disagrees with {key}"
            );
            if verified.insert(digest) {
                let payload = project
                    .step_assets
                    .get(digest)
                    .with_context(|| format!("Missing embedded {key} from STEP repair"))?;
                ensure!(
                    hash(&STANDARD.decode(payload)?) == digest,
                    "Embedded STEP repair {key} hash mismatch"
                );
            }
        }
    }
    Ok(())
}

/// Import from original bytes, retaining the two complete assets and evidence.
pub fn import(project: &mut Project, id: &str, source: &[u8], cap: f64) -> Result<Value> {
    let repair = repair(source, cap)?;
    let mut imported = crate::project::import_step(project, id, &repair.step)?;
    let key = hash(source);
    project
        .step_assets
        .insert(key.clone(), STANDARD.encode(source));
    let root = project
        .parts
        .iter_mut()
        .chain(&mut project.assemblies)
        .find(|v| v["id"] == id)
        .context("Imported root is missing")?;
    root["step_import"]["source_asset"] = json!(key);
    root["step_import"]["repair"] = repair.report.clone();
    imported["source_asset"] = json!(key);
    imported["repair"] = repair.report;
    Ok(imported)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn readback_rejects_close_analytically_different_trim_curves_inside_user_cap() {
        let body = |rise: f64| {
            let solid = crate::parts::build_part(&json!({"id":"half_disc","features":[{
                "id":"section","op":"extrude","length":1,"profile":{"start":[-2,0],
                "segments":[{"via":[0,rise],"to":[2,0]},{"to":[-2,0]}]}
            }]}))
            .unwrap();
            integrity::brep(&solid).unwrap()
        };
        let before = body(2.0);
        let moved = body(2.0001);
        // The arc shares both endpoints and differs by only 0.0001 mm at its
        // highest point. The readback guard is independent of the 0.004 mm
        // repair cap and checks the circular sweep analytically.
        assert!(comparison(&before, &before, &before, 0.004).is_ok());
        let error = comparison(&before, &moved, &before, 0.004).unwrap_err();
        assert!(error.to_string().contains("changed 3D trim"), "{error:#}");
    }
}
