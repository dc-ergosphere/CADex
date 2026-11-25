use super::{Dir, ambient_authority, digest, link, read_file, verify_open};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::Path};

fn open_child(dir: &Dir, name: &str) -> Result<Dir> {
    let info = dir.symlink_metadata(name)?;
    ensure!(
        info.is_dir() && !link(&info),
        "Expected an unlinked package directory {name}"
    );
    Ok(dir.open_dir(name)?)
}

pub fn verify_family(path: &Path, manufacturing: bool) -> Result<Value> {
    let dir = Dir::open_ambient_dir(path, ambient_authority())?;
    let source = read_file(&dir, "family.json").context("Read family master")?;
    let master = crate::json_io::project(&source)?;
    let revision = format!("{:x}", Sha256::digest(&source));
    let register =
        crate::json_io::value(&read_file(&dir, "register.json").context("Read family register")?)?;
    ensure!(
        register["format"] == "cadex-family/1",
        "Unknown family register format"
    );
    ensure!(
        register["master_revision"] == revision,
        "Family master revision disagrees with register"
    );
    let variants = crate::configurations::catalog(&master)?;
    let recorded = register["members"]
        .as_object()
        .context("Expected registered members")?;
    ensure!(
        !variants.is_empty()
            && variants.len() == recorded.len()
            && variants.keys().all(|k| recorded.contains_key(k)),
        "Family register must contain every named configuration exactly once"
    );
    let packages = open_child(&dir, "variants")?;
    let mut members = BTreeMap::new();
    let mut passed = true;
    for (name, spec) in variants {
        let audit = (|| -> Result<Value> {
            let package = open_child(&packages, &name)?;
            let bytes = crate::json_io::project_bytes(&spec.project(&master))?;
            let expected = format!("{:x}", Sha256::digest(&bytes));
            let record = &recorded[&name];
            ensure!(
                record["source_revision"] == expected
                    && digest(&package, "design.json")? == expected,
                "Configured design disagrees with family master"
            );
            ensure!(
                record["parameters"] == spec.resolved_parameters
                    && record["inheritance"] == json!(spec.inheritance),
                "Registered parameter values or inheritance disagree with master"
            );
            ensure!(
                record["manifest_sha256"] == digest(&package, "manifest.json")?,
                "Package manifest digest disagrees with family register"
            );
            Ok(serde_json::to_value(verify_open(
                Ok(package),
                manufacturing,
            ))?)
        })()
        .unwrap_or_else(|e| json!({"passed":false,"error":format!("{e:#}")}));
        passed &= audit["passed"] == true;
        members.insert(name, audit);
    }
    Ok(json!({"passed":passed,"master_revision":revision,"members":members}))
}
