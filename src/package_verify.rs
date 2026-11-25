//! Read-only verification of a manufacturing package against its bundled source.
mod family;
mod inventory;
mod manufacturing;
pub use family::verify_family;

use anyhow::{Context, Result, ensure};
use cap_std::{
    ambient_authority,
    fs::{Dir, File, Metadata},
};
use inventory::Inventory;
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    path::{Path, PathBuf},
};

#[derive(Serialize)]
pub struct Report {
    pub passed: bool,
    source_revision: Option<String>,
    verified_files: usize,
    required_files: usize,
    integrity: Checks,
    manufacturing: Checks,
}
#[derive(Serialize)]
struct Checks {
    status: &'static str,
    discrepancies: Vec<Discrepancy>,
}
#[derive(Serialize)]
struct Discrepancy {
    code: &'static str,
    target: String,
    detail: String,
}
impl Checks {
    fn new(status: &'static str) -> Self {
        Self {
            status,
            discrepancies: Vec::new(),
        }
    }
    fn issue(&mut self, code: &'static str, target: impl Into<String>, detail: impl Into<String>) {
        self.status = "failed";
        self.discrepancies.push(Discrepancy {
            code,
            target: target.into(),
            detail: detail.into(),
        });
    }
}

fn valid_path(name: &str) -> bool {
    name.split('/').all(|c| {
        if c.is_empty()
            || c.ends_with(['.', ' '])
            || c.chars()
                .any(|c| c.is_control() || "<>:\"\\|?*".contains(c))
        {
            return false;
        }
        let stem = c
            .split('.')
            .next()
            .unwrap()
            .trim_end_matches(' ')
            .to_ascii_uppercase();
        !matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        ) && !["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(prefix).is_some_and(|n| {
                n.chars().count() == 1
                    && n.chars()
                        .all(|c| c.is_ascii_digit() || "Â¹Â²Â³".contains(c))
            })
        })
    })
}

fn link(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use cap_std::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

/// The directory handle confines each lookup even if a component changes during the audit.
fn open_file(dir: &Dir, name: &str) -> Result<File> {
    ensure!(
        valid_path(name),
        "Expected a portable package-relative file path"
    );
    let mut prefix = PathBuf::new();
    for component in name.split('/') {
        prefix.push(component);
        let metadata = dir.symlink_metadata(&prefix)?;
        ensure!(
            !link(&metadata),
            "Link or reparse point at {}",
            prefix.display()
        );
        if prefix == Path::new(name) {
            ensure!(metadata.is_file(), "Expected a regular file");
        }
    }
    let file = dir.open(name)?;
    ensure!(file.metadata()?.is_file(), "Expected a regular file");
    Ok(file)
}
fn read_file(dir: &Dir, name: &str) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    open_file(dir, name)?.read_to_end(&mut bytes)?;
    Ok(bytes)
}
fn digest(dir: &Dir, name: &str) -> Result<String> {
    let mut hash = Sha256::new();
    std::io::copy(&mut open_file(dir, name)?, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}
fn hash_string(v: &Value) -> Option<&str> {
    v.as_str()
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}

pub fn verify(dir: &Path, manufacturing: bool) -> Report {
    verify_open(
        Dir::open_ambient_dir(dir, ambient_authority()).context("Open package directory"),
        manufacturing,
    )
}

fn verify_open(dir: Result<Dir>, manufacturing: bool) -> Report {
    let mut report = Report {
        passed: false,
        source_revision: None,
        verified_files: 0,
        required_files: 0,
        integrity: Checks::new("passed"),
        manufacturing: Checks::new(if manufacturing {
            "unavailable"
        } else {
            "not_requested"
        }),
    };
    if let Err(e) = dir.and_then(|dir| inspect(dir, manufacturing, &mut report)) {
        report
            .integrity
            .issue("inventory_unavailable", "package", format!("{e:#}"));
    }
    report.passed = report.integrity.status == "passed"
        && (!manufacturing || report.manufacturing.status == "passed");
    report
}

fn inspect(dir: Dir, manufacturing: bool, report: &mut Report) -> Result<()> {
    let manifest =
        crate::json_io::value(&read_file(&dir, "manifest.json").context("Read manifest.json")?)
            .context("Parse manifest.json")?;
    let source = read_file(&dir, "design.json");
    let revision = source
        .as_ref()
        .ok()
        .map(|s| format!("{:x}", Sha256::digest(s)));
    report.source_revision = revision.clone();
    if hash_string(&manifest["source_revision"])
        .zip(revision.as_deref())
        .is_none_or(|(a, b)| !a.eq_ignore_ascii_case(b))
    {
        report.integrity.issue(
            "source_revision",
            "design.json",
            "Source bytes must match manifest.source_revision",
        );
    }
    let hashes = manifest["sha256"]
        .as_object()
        .context("manifest.sha256 must map file paths to SHA-256 digests")?;
    let mut checked = BTreeSet::new();
    let mut names = BTreeSet::new();
    for (file, value) in hashes {
        if !valid_path(file)
            || !names.insert(file.to_ascii_lowercase())
            || file.eq_ignore_ascii_case("manifest.json")
        {
            report.integrity.issue(
                "invalid_path",
                file,
                "Expected a distinct portable package-relative file name",
            );
            continue;
        }
        let Some(expected) = hash_string(value) else {
            report.integrity.issue(
                "invalid_digest",
                file,
                "Expected a 64-digit hexadecimal SHA-256",
            );
            continue;
        };
        let actual = if file == "design.json" {
            revision.clone().context("Could not read design.json")
        } else {
            digest(&dir, file)
        };
        match actual {
            Err(e) => report
                .integrity
                .issue("unreadable_file", file, format!("{e:#}")),
            Ok(actual) if !actual.eq_ignore_ascii_case(expected) => report.integrity.issue(
                "hash_mismatch",
                file,
                format!("Expected {expected}, found {actual}"),
            ),
            Ok(_) => {
                checked.insert(file.as_str());
            }
        }
    }
    report.verified_files = checked.len();
    let p = crate::json_io::project(&source.context("Read design.json")?)
        .context("Parse design.json")?;
    let version = manifest["cadex_version"]
        .as_str()
        .context("Missing manifest.cadex_version")?;
    let version_core = version.split(['-', '+']).next().unwrap_or_default();
    let components: Vec<u64> = version_core
        .split('.')
        .map(str::parse)
        .collect::<std::result::Result<_, _>>()
        .context("Invalid cadex_version")?;
    ensure!(
        components.len() == 3 && components[0] == 1,
        "Unsupported CADex package version {version}"
    );
    let views = components.as_slice() != [1, 0, 0] || manifest.get("views").is_some();
    let inventory =
        Inventory::from_source(&p, views).context("Derive package inventory from design.json")?;
    report.required_files = inventory.required.len();
    for name in &inventory.required {
        if !hashes.contains_key(name) {
            report.integrity.issue(
                "missing_hash",
                name,
                "Required output is absent from manifest.sha256",
            );
            if let Err(e) = open_file(&dir, name) {
                report
                    .integrity
                    .issue("unreadable_file", name, format!("{e:#}"));
            }
        }
    }
    declarations(&manifest, &inventory, views, &mut report.integrity);
    let source_checks = p
        .checks
        .iter()
        .map(crate::project::id)
        .collect::<Result<Vec<_>>>()?;
    let recorded_checks = manifest["validation"]["checks"]
        .as_array()
        .map(|rows| Value::Array(rows.iter().map(|r| r["id"].clone()).collect()))
        .unwrap_or(Value::Null);
    compare(
        &mut report.integrity,
        "manifest.validation.checks",
        &recorded_checks,
        &json!(source_checks),
    );
    if manufacturing {
        report.manufacturing = Checks::new("passed");
        manufacturing::audit(
            &dir,
            &p,
            &inventory,
            &checked,
            hashes,
            &mut report.manufacturing,
        );
    }
    Ok(())
}

fn compare(checks: &mut Checks, name: &str, actual: &Value, expected: &Value) {
    if actual == expected {
        return;
    }
    if let (Some(a), Some(b)) = (actual.as_object(), expected.as_object()) {
        for field in a.keys().chain(b.keys()).collect::<BTreeSet<_>>() {
            let target = format!("{name}.{field}");
            match (a.get(field), b.get(field)) {
                (Some(value), Some(wanted)) => compare(checks, &target, value, wanted),
                (None, Some(_)) => checks.issue(
                    "inventory_mismatch",
                    target,
                    "Required source declaration is absent from the manifest",
                ),
                (Some(_), None) => checks.issue(
                    "inventory_mismatch",
                    target,
                    "Manifest declaration has no corresponding source entry",
                ),
                _ => unreachable!(),
            }
        }
        return;
    }
    if let (Some(a), Some(b)) = (actual.as_array(), expected.as_array())
        && a.iter().chain(b).all(Value::is_string)
    {
        let a_set: BTreeSet<_> = a.iter().filter_map(Value::as_str).collect();
        let b_set: BTreeSet<_> = b.iter().filter_map(Value::as_str).collect();
        if a.len() != a_set.len() {
            checks.issue(
                "inventory_mismatch",
                name,
                "Duplicate entries in manifest list",
            );
        }
        for value in b_set.difference(&a_set) {
            checks.issue("inventory_mismatch", name, format!("Missing {value}"));
        }
        for value in a_set.difference(&b_set) {
            checks.issue("inventory_mismatch", name, format!("Unexpected {value}"));
        }
        return;
    }
    checks.issue(
        "inventory_mismatch",
        name,
        format!("Expected {expected}, found {actual}"),
    );
}
fn declarations(manifest: &Value, inv: &Inventory<'_>, views: bool, checks: &mut Checks) {
    if !inv.bends.is_empty() || manifest.get("bend_schedules").is_some() {
        let bend_files: BTreeMap<_, _> = inv
            .bends
            .iter()
            .map(|id| (id, format!("bends/{id}.csv")))
            .collect();
        compare(
            checks,
            "manifest.bend_schedules",
            &manifest["bend_schedules"],
            &json!(bend_files),
        );
    }
    if !inv.hole_setups.is_empty() || manifest.get("hole_setups").is_some() {
        compare(
            checks,
            "manifest.hole_setups",
            &manifest["hole_setups"],
            &json!(inv.hole_setups),
        );
    }
    compare(
        checks,
        "manifest.drawing_coverage",
        &manifest["drawing_coverage"],
        &json!(inv.sheets),
    );
    if views {
        let expected: BTreeMap<_, _> = inv
            .roots
            .iter()
            .map(|id| (id, format!("views/{id}.html")))
            .collect();
        compare(
            checks,
            "manifest.views",
            &manifest["views"],
            &json!(expected),
        );
    }
    let mut flats = manifest["flat_patterns"].clone();
    if let Some(rows) = flats.as_object_mut() {
        for (name, row) in rows {
            if row["exported"] == false {
                if row["reason"].as_str().is_none_or(|s| s.trim().is_empty()) {
                    checks.issue("flat_declaration", name, "An unmapped flat needs a reason");
                }
                if let Some(fields) = row.as_object_mut() {
                    fields.remove("reason");
                }
            }
        }
    }
    compare(
        checks,
        "manifest.flat_patterns",
        &flats,
        &inv.flat_declarations(),
    );
    for (key, assembly) in [("purchased_parts", false), ("purchased_assemblies", true)] {
        let expected: BTreeMap<_, _> = inv
            .purchases
            .iter()
            .filter(|(name, _)| inv.assembly_ids.contains(**name) == assembly)
            .collect();
        if !expected.is_empty() || manifest.get(key).is_some() {
            compare(
                checks,
                &format!("manifest.{key}"),
                &manifest[key],
                &json!(expected),
            );
        }
    }
    if !inv.internals.is_empty() || manifest.get("vendor_internal_definitions").is_some() {
        compare(
            checks,
            "manifest.vendor_internal_definitions",
            &manifest["vendor_internal_definitions"],
            &json!(inv.internals),
        );
    }
    let definitions: Vec<_> = inv.sheets.keys().copied().collect();
    compare(
        checks,
        "manifest.validation.objects",
        &manifest["validation"]["objects"],
        &json!(definitions),
    );
    let count: usize = inv.sheets.values().map(BTreeSet::len).sum();
    compare(
        checks,
        "manifest.validation.drawings",
        &manifest["validation"]["drawings"],
        &json!(count),
    );
}
