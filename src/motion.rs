//! Sample named assembly poses and check solid intersections at each sample.
use crate::project::{Model, Project};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

/// Uniform sampling including start and end. The envelope is the union of
/// sampled bounding boxes. Geometry between adjacent poses is untested.
pub fn sweep(
    project: &Project,
    assembly: &str,
    parameter: &str,
    start: f64,
    end: f64,
    steps: usize,
) -> Result<Value> {
    ensure!(steps > 0, "A sweep requires at least one interval");
    ensure!(
        start.is_finite() && end.is_finite(),
        "Sweep limits must be finite"
    );
    let index = project
        .assemblies
        .iter()
        .position(|a| a["id"] == assembly)
        .with_context(|| format!("Unknown assembly {assembly}"))?;
    let mut pose = project.clone();
    ensure!(
        pose.assemblies[index]["parameters"]
            .get(parameter)
            .is_some_and(|v| v.is_number() || v.is_string()),
        "Unknown numeric assembly parameter {assembly}.{parameter}"
    );
    let mut samples = Vec::new();
    samples.try_reserve_exact(
        steps
            .checked_add(1)
            .context("Sweep sample count overflow")?,
    )?;
    let mut envelope = [
        f64::INFINITY,
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    let mut first_hit = None;
    let mut peak_hit = None;
    let mut peak_volume = 0.;
    let mut colliding = 0;
    let mut model = Model::build_parts(project)?;
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        let position = (1. - t) * start + t * end;
        pose.assemblies[index]["parameters"][parameter] = json!(position);
        let context = || format!("Sweep sample {i}: {assembly}.{parameter} = {position}");
        model.place_assemblies(&pose).with_context(context)?;
        let bounds = model.shape(assembly)?.bounds();
        for d in 0..3 {
            envelope[d] = envelope[d].min(bounds[d]);
            envelope[d + 3] = envelope[d + 3].max(bounds[d + 3]);
        }
        let contacts = model.clashes(assembly).with_context(context)?;
        let pairs = contacts
            .as_array()
            .context("Expected interference pair list")?;
        if !pairs.is_empty() {
            colliding += 1;
            first_hit.get_or_insert_with(|| json!({"index":i,"position":position}));
        }
        for pair in pairs {
            let volume = pair["volume_mm3"]
                .as_f64()
                .context("Expected intersection volume")?;
            if volume > peak_volume {
                peak_volume = volume;
                peak_hit = Some(json!({"index":i,"position":position,"contact":pair}));
            }
        }
        samples.push(json!({"index":i,"position":position,"bounds_mm":bounds,"contacts":contacts}));
    }
    Ok(json!({
        "assembly":assembly, "parameter":parameter, "analysis":"discrete_positions",
        "continuous_collision_detection": false, "steps":steps, "sample_count":samples.len(),
        "colliding_samples":colliding, "sampled_bounds_mm":envelope,
        "first_collision":first_hit, "largest_pair_overlap":peak_hit, "samples":samples,
    }))
}
