use crate::{hash, parent};
use anyhow::{Context, Result, ensure};
use cadex::{
    kernel::Shape,
    project::{Model, Project},
};
use serde_json::{Value, json};
use std::{fs, path::Path};

#[derive(Clone, Copy, clap::ValueEnum)]
pub(crate) enum Target {
    /// Single AP242 Part 21 file with solid geometry and mechanism relationships.
    Ap242,
    /// Assembly STEP and an Inventor external iLogic rule to build native relationships.
    Inventor,
}

pub(crate) fn write(
    project: &Project,
    model: &Model,
    assembly: &str,
    output: &Path,
    target: Target,
    revision: &str,
) -> Result<Value> {
    ensure!(
        !output.try_exists()?,
        "Choose a new motion export directory"
    );
    let mechanism = cadex::motion_exchange::resolve(project, model, assembly)?;
    fs::create_dir_all(parent(output))?;
    let stage = tempfile::Builder::new()
        .prefix(".cadex-motion-")
        .tempdir_in(parent(output))?;
    let mut files = serde_json::Map::new();
    let mut geometry = Vec::new();
    let (route, filename) = match target {
        Target::Ap242 => {
            cadex::step::write_ap242_motion(model, assembly, &mechanism, &mut geometry)?;
            ("ap242", "mechanism.step")
        }
        Target::Inventor => {
            cadex::step::write(model, assembly, &mut geometry)?;
            let mut rule = Vec::new();
            cadex::inventor_exchange::write_rule(
                model, assembly, &mechanism, &geometry, &mut rule,
            )?;
            let name = "Build mechanism.iLogicVb";
            fs::write(stage.path().join(name), &rule)?;
            files.insert(name.into(), json!(hash(&rule)));
            ("inventor", "geometry.step")
        }
    };
    let recovered = Shape(cadex::step::read_solids(&geometry)?);
    cadex::step::verify_roundtrip(model, assembly, &recovered)
        .with_context(|| format!("Checking the {route} STEP at its exported pose"))?;
    fs::write(stage.path().join(filename), &geometry)?;
    files.insert(filename.into(), json!(hash(&geometry)));
    cadex::output::publish_directory(stage.path(), output)
        .context("Publishing the motion export")?;
    Ok(json!({
        "target": route, "directory": output, "assembly": assembly, "revision": revision,
        "step": filename, "sha256": files, "verified_solids": recovered.0.len(),
        "links": mechanism.links.len(), "joints": mechanism.joints.len(),
        "drives": mechanism.drives.len(),
    }))
}
