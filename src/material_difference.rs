//! Native material additions and removals between two part or installed-leaf revisions.
mod surface;
use crate::{
    inspection, integrity, json_io, kernel::Shape, output, project::Model, step, step_trim, viewer,
};
use anyhow::{Context, Result, ensure};
use cadrum::Solid;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};
pub use surface::deviation;

struct Selection {
    part: String,
    solid: Solid,
}

fn select(bytes: &[u8], object: &str, occurrence: Option<&str>) -> Result<Option<Selection>> {
    let doc = json_io::project(bytes)?;
    let model = Model::build(&doc)?;
    let part = doc.parts.iter().any(|p| p["id"] == object);
    let assembly = doc.assemblies.iter().any(|p| p["id"] == object);
    if !part && !assembly {
        return Ok(None);
    }
    let path = match occurrence {
        Some(path) => {
            ensure!(
                assembly,
                "An installed occurrence requires an assembly root, got part {object}"
            );
            if !model.leaves(object)?.iter().any(|leaf| leaf.path == path) {
                return Ok(None);
            }
            path
        }
        None => {
            ensure!(
                part,
                "For assembly {object}, select one installed leaf with --occurrence"
            );
            object
        }
    };
    let (reference, shape) = inspection::occurrence(&model, object, path)?;
    let [solid]: [Solid; 1] = shape
        .0
        .try_into()
        .map_err(|_| anyhow::anyhow!("Expected one solid for {path}"))?;
    Ok(Some(Selection {
        part: reference.into(),
        solid,
    }))
}

fn region(name: &str, shape: &Shape, dir: &Path) -> Result<Value> {
    let mut files = vec![];
    for (index, solid) in shape.0.iter().enumerate() {
        integrity::validate(solid)
            .with_context(|| format!("Invalid {name} solid {}", index + 1))?;
        ensure!(
            solid.volume().is_finite() && solid.volume() > 0.,
            "Invalid {name} material volume"
        );
        let file = format!("{name}-{:03}.step", index + 1);
        let bytes = step_trim::write_part(std::slice::from_ref(solid))?;
        let checked = Shape(step::read_solids(&bytes)?);
        step::verify_shapes(&file, &Shape(vec![solid.clone()]), &checked, None)?;
        fs::write(dir.join(&file), &bytes)?;
        files.push(json!({"file":file,"sha256":format!("{:x}",Sha256::digest(&bytes)),"volume_mm3":solid.volume()}));
    }
    Ok(
        json!({"volume_mm3":shape.volume(),"solids":shape.0.len(),"step":files,
        "bounds_mm":(!shape.0.is_empty()).then(|| shape.bounds())}),
    )
}

pub fn issue(
    before: &[u8],
    after: &[u8],
    object: &str,
    occurrence: Option<&str>,
    dest: &Path,
) -> Result<Value> {
    ensure!(
        !dest.try_exists()?,
        "Choose a new material comparison directory"
    );
    let a = select(before, object, occurrence).context("Before revision")?;
    let b = select(after, object, occurrence).context("After revision")?;
    ensure!(
        a.is_some() || b.is_some(),
        "Object {object} and selected leaf {occurrence:?} were absent in both revisions"
    );
    let (removed, added, retained) = match (&a, &b) {
        (Some(a), Some(b)) => {
            let (left, right) = (&a.solid, &b.solid);
            (
                Shape(
                    (left - right)
                        .build_vec()
                        .context("Subtract revised material from original")?,
                ),
                Shape(
                    (right - left)
                        .build_vec()
                        .context("Subtract original material from revision")?,
                ),
                Shape(
                    (left * right)
                        .build_vec()
                        .context("Intersect before and after material")?,
                ),
            )
        }
        (Some(a), None) => (Shape(vec![a.solid.clone()]), Shape(vec![]), Shape(vec![])),
        (None, Some(b)) => (Shape(vec![]), Shape(vec![b.solid.clone()]), Shape(vec![])),
        (None, None) => unreachable!(),
    };
    let va = a.as_ref().map_or(0., |v| v.solid.volume());
    let vb = b.as_ref().map_or(0., |v| v.solid.volume());
    let common = retained.volume();
    let errors = [
        (va - common - removed.volume()).abs(),
        (vb - common - added.volume()).abs(),
    ];
    // Numerical balance guards against a Boolean that silently drops material.
    // This threshold never filters pieces from the output.
    let balance = 1e-6 + 1e-8 * va.max(vb);
    ensure!(
        errors.iter().all(|e| *e <= balance),
        "Boolean regions do not balance source volumes within {balance} mm³: {errors:?}"
    );
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let stage = tempfile::tempdir_in(parent)?;
    let regions = json!({
        "removed":region("removed",&removed,stage.path())?,
        "added":region("added",&added,stage.path())?,
        "retained":region("retained",&retained,stage.path())?,
    });
    let html = stage.path().join("comparison.html");
    viewer::material_review(&removed, &added, &retained, &html)?;
    let report = json!({
        "format":"cadex-material-comparison/1","object":object,"occurrence":occurrence,
        "coordinate_system":if occurrence.is_some() {"assembly"} else {"part"},
        "before_revision":format!("{:x}",Sha256::digest(before)),"after_revision":format!("{:x}",Sha256::digest(after)),
        "before_part":a.as_ref().map(|v| &v.part),"after_part":b.as_ref().map(|v| &v.part),
        "before_volume_mm3":va,"after_volume_mm3":vb,"regions":regions,
        "volume_balance_tolerance_mm3":balance,"volume_balance_errors_mm3":errors,
        "viewer":{"file":"comparison.html","sha256":format!("{:x}",Sha256::digest(fs::read(html)?))}
    });
    fs::write(
        stage.path().join("report.json"),
        serde_json::to_vec_pretty(&report)?,
    )?;
    output::publish_directory(stage.path(), dest).context("Publish material comparison")?;
    Ok(report)
}
