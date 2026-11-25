use super::{Model, Project, hash, package, parent, read, save_bytes, validate};
use anyhow::{Context, Result, ensure};
use cadex::{
    configurations::{self, Resolved},
    json_io::project_bytes,
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path};

fn guard(bytes: &[u8], expect: Option<&str>) -> Result<String> {
    let revision = hash(bytes);
    ensure!(
        expect.is_none_or(|e| e.eq_ignore_ascii_case(&revision)),
        "Family master revision differs from --expect; found {revision}"
    );
    Ok(revision)
}

fn checked(master: &Project, name: &str, variant: &Resolved) -> Result<(Project, Value)> {
    let child = variant.project(master);
    let model = Model::build(&child).with_context(|| format!("Configuration {name}"))?;
    let validation = validate(&child, &model).with_context(|| format!("Configuration {name}"))?;
    Ok((child, validation))
}

pub(super) fn list(path: &Path, rebuild: bool) -> Result<Value> {
    let (master, bytes) = read(path)?;
    let mut variants = BTreeMap::new();
    for (name, spec) in configurations::catalog(&master)? {
        let mut row = serde_json::to_value(&spec)?;
        if rebuild {
            let (child, validation) = checked(&master, &name, &spec)?;
            row["validation"] = validation;
            row["source_revision"] = json!(hash(&project_bytes(&child)?));
        }
        variants.insert(name, row);
    }
    Ok(json!({"master_revision":hash(&bytes),"configurations":variants}))
}

pub(super) fn compare(
    path: &Path,
    before: &str,
    after: &str,
    object: Option<&str>,
) -> Result<Value> {
    let (master, bytes) = read(path)?;
    let configs = configurations::catalog(&master)?;
    let selected = |name: &str| -> Result<Vec<u8>> {
        let settings = configs
            .get(name)
            .with_context(|| format!("Unknown configuration {name}"))?;
        Ok(project_bytes(&settings.project(&master))?)
    };
    let mut report = cadex::compare::report(&selected(before)?, &selected(after)?, object)?;
    report["master_revision"] = json!(hash(&bytes));
    report["before_configuration"] = json!(before);
    report["after_configuration"] = json!(after);
    Ok(report)
}

pub(super) fn configure(
    path: &Path,
    name: &str,
    output: &Path,
    expect: Option<&str>,
) -> Result<Value> {
    let (master, bytes) = read(path)?;
    let revision = guard(&bytes, expect)?;
    let mut variants = configurations::catalog(&master)?;
    let variant = variants
        .remove(name)
        .with_context(|| format!("Unknown configuration {name}"))?;
    let (child, validation) = checked(&master, name, &variant)?;
    let configured = save_bytes(output, &project_bytes(&child)?, None)?;
    Ok(
        json!({"name":name,"output":output,"master_revision":revision,"source_revision":configured,"parameters":variant.resolved_parameters,"validation":validation}),
    )
}

pub(super) fn issue(
    path: &Path,
    output: &Path,
    expect: Option<&str>,
    manufacturing: bool,
) -> Result<Value> {
    let (master, source) = read(path)?;
    let revision = guard(&source, expect)?;
    let variants = configurations::catalog(&master)?;
    ensure!(
        !variants.is_empty(),
        "A family package requires at least one named configuration"
    );
    ensure!(
        !output.try_exists()?,
        "Choose a new family package directory"
    );
    fs::create_dir_all(parent(output))?;
    let staging = tempfile::tempdir_in(parent(output))?;
    fs::write(staging.path().join("family.json"), source)?;
    let packages = staging.path().join("variants");
    fs::create_dir(&packages)?;
    let mut members = BTreeMap::new();
    for (name, variant) in variants {
        let child = variant.project(&master);
        let bytes = project_bytes(&child)?;
        let child_rev = hash(&bytes);
        let model = Model::build(&child).with_context(|| format!("Configuration {name}"))?;
        let folder = packages.join(&name);
        package(&child, &model, &child_rev, &bytes, &folder)
            .with_context(|| format!("Package configuration {name}"))?;
        let audit = cadex::package_verify::verify(&folder, manufacturing);
        ensure!(
            audit.passed,
            "Configuration {name} package verification failed: {}",
            serde_json::to_value(audit)?
        );
        let manifest_hash = hash(&fs::read(folder.join("manifest.json"))?);
        members.insert(name,json!({"source_revision":child_rev,"manifest_sha256":manifest_hash,"parameters":variant.resolved_parameters,"inheritance":variant.inheritance}));
    }
    let register = json!({"format":"cadex-family/1","master_revision":revision,"members":members});
    fs::write(
        staging.path().join("register.json"),
        serde_json::to_vec_pretty(&register)?,
    )?;
    cadex::output::publish_directory(staging.path(), output)
        .context("Publish to a new family package directory")?;
    Ok(json!({"output":output,"register":register,"manufacturing_checked":manufacturing}))
}
