use super::{Checks, Inventory, hash_string, read_file};
use crate::project::{Project, evaluated_spec};
use anyhow::{Context, Result, ensure};
use cap_std::fs::Dir;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

/// Tie the parsed CSV/report to the manifest, including a file changed between audit passes.
fn verified_bytes(dir: &Dir, name: &str, hashes: &Map<String, Value>) -> Result<Vec<u8>> {
    let expected = hashes
        .get(name)
        .and_then(hash_string)
        .context("Missing a valid manifest hash")?;
    let bytes = read_file(dir, name)?;
    ensure!(
        format!("{:x}", Sha256::digest(&bytes)).eq_ignore_ascii_case(expected),
        "File contents differ from their manifest hash"
    );
    Ok(bytes)
}

fn table(
    dir: &Dir,
    path: &str,
    hashes: &Map<String, Value>,
    expected: BTreeMap<&str, Value>,
    checks: &mut Checks,
) -> Result<()> {
    let bytes = verified_bytes(dir, path, hashes)?;
    let mut reader =
        csv::Reader::from_reader(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes));
    let header = reader.headers()?.clone();
    let columns: BTreeMap<_, _> = header.iter().enumerate().map(|(i, h)| (h, i)).collect();
    ensure!(header.len() == columns.len(), "Duplicate CSV header");
    let reference = *columns.get("ref").context("Missing ref column")?;
    let mut seen = BTreeSet::new();
    for row in reader.records() {
        let row = row?;
        let name = &row[reference];
        let target = format!("{path} [{name}]");
        if !seen.insert(name.to_owned()) {
            checks.issue("duplicate_row", &target, "Definition occurs more than once");
        }
        let Some(wanted) = expected.get(name) else {
            checks.issue(
                "unexpected_row",
                &target,
                "Definition is outside this order or cut schedule",
            );
            continue;
        };
        for (field, value) in wanted.as_object().context("Invalid expected row")? {
            let actual = columns.get(field.as_str()).map(|i| &row[*i]);
            let matches = match value {
                Value::Number(number) if number.is_u64() => {
                    actual.and_then(|s| s.parse::<u64>().ok()) == number.as_u64()
                }
                Value::Number(number) => {
                    actual.and_then(|s| s.parse::<f64>().ok()).is_some_and(|v| {
                        let n = number.as_f64().unwrap();
                        (v - n).abs() <= 1e-9_f64.max(n.abs() * 1e-12)
                    })
                }
                Value::Null => actual == Some(""),
                Value::String(text) => actual == Some(text.as_str()),
                _ => false,
            };
            if !matches {
                checks.issue(
                    "incorrect_field",
                    &target,
                    format!("{field}: expected {value}, found {actual:?}"),
                );
            }
        }
    }
    for name in expected.keys() {
        if !seen.contains(*name) {
            checks.issue(
                "missing_row",
                path,
                format!("Missing installed definition {name}"),
            );
        }
    }
    Ok(())
}

pub(super) fn audit(
    dir: &Dir,
    p: &Project,
    inv: &Inventory<'_>,
    checked: &BTreeSet<&str>,
    hashes: &Map<String, Value>,
    checks: &mut Checks,
) {
    let parts: BTreeMap<_, _> = p
        .parts
        .iter()
        .map(|s| (s["id"].as_str().unwrap(), s))
        .collect();
    for setup in &p.hole_setups {
        let name = setup["id"].as_str().unwrap_or_default();
        let path = format!("setups/{name}.csv");
        let pdf = format!("setups/{name}.pdf");
        let inspect = || -> Result<()> {
            let data = verified_bytes(dir, &path, hashes)?;
            crate::hole_map::audit_csv(p, setup, &data)?;
            let sheet = verified_bytes(dir, &pdf, hashes)?;
            ensure!(
                sheet.starts_with(b"%PDF-") && sheet.trim_ascii_end().ends_with(b"%%EOF"),
                "Missing or incomplete setup PDF"
            );
            Ok(())
        };
        if let Err(err) = inspect() {
            checks.issue("invalid_hole_setup", &path, format!("{err:#}"));
        }
    }
    let installed: BTreeSet<_> = inv
        .roots
        .iter()
        .flat_map(|root| inv.orders[root].keys().copied())
        .collect();
    for name in installed {
        if inv.purchases.contains_key(name) {
            continue;
        }
        let drawings = &inv.sheets[name];
        if drawings.is_empty() {
            checks.issue(
                "missing_shop_drawing",
                name,
                "Installed fabricated part has no drawing definition",
            );
        } else if !drawings
            .iter()
            .any(|id| checked.contains(format!("sheets/{id}.pdf").as_str()))
        {
            checks.issue(
                "missing_verified_drawing",
                name,
                "No declared shop PDF passed integrity verification",
            );
        }
        if let Some(&(feature, mapped)) = inv.flats.get(name) {
            if !mapped {
                checks.issue(
                    "unmapped_flat",
                    name,
                    "Formed part has additional geometry without a supported developed blank",
                );
                continue;
            }
            let dxf = format!("flats/{name}.dxf");
            if !checked.contains(dxf.as_str()) {
                checks.issue(
                    "missing_cut_file",
                    &dxf,
                    "The developed blank must pass integrity verification",
                );
            }
            let path = format!("flats/{name}.json");
            let validate = || -> Result<()> {
                let actual = crate::json_io::value(&verified_bytes(dir, &path, hashes)?)?;
                let expected = crate::sheet_metal::nominal_flat_report(
                    &evaluated_spec(p, parts[name])?,
                    feature,
                )?;
                let canonical = crate::json_io::value(&serde_json::to_vec(&expected)?)?;
                ensure!(
                    actual == canonical,
                    "Bend schedule or punch layout differs from the source feature"
                );
                Ok(())
            };
            if let Err(e) = validate() {
                checks.issue("flat_report", &path, format!("{e:#}"));
            }
        }
    }
    for &name in &inv.bends {
        let validate = || -> Result<()> {
            let row = crate::tube_routing::part_schedule(p, &evaluated_spec(p, parts[name])?, 1)?;
            let path = format!("bends/{name}");
            let actual =
                crate::json_io::value(&verified_bytes(dir, &format!("{path}.json"), hashes)?)?;
            let expected = crate::json_io::value(&serde_json::to_vec(&row)?)?;
            ensure!(
                actual == expected,
                "Developed length or bend setup differs from source"
            );
            let mut tabular = Vec::new();
            crate::tube_routing::write_csv(&[row], &mut tabular)?;
            ensure!(
                verified_bytes(dir, &format!("{path}.csv"), hashes)? == tabular,
                "Bend CSV differs from source"
            );
            Ok(())
        };
        if let Err(e) = validate() {
            checks.issue("bend_schedule", name, format!("{e:#}"));
        }
    }
    for &subject in &inv.bom_subjects {
        let quantities = &inv.orders[subject];
        let extended = quantities.keys().any(|r| inv.purchases.contains_key(*r));
        let expected = quantities
            .iter()
            .map(|(&r, &qty)| {
                let mut row = json!({"ref":r,"quantity":qty});
                if extended {
                    let buy = inv
                        .purchases
                        .get(r)
                        .map(|v| json!(v))
                        .unwrap_or(Value::Null);
                    for field in ["manufacturer", "part_number", "description", "source_url"] {
                        row[field] = buy[field].clone();
                    }
                }
                (r, row)
            })
            .collect();
        let path = format!("bom/{subject}.csv");
        if let Err(e) = table(dir, &path, hashes, expected, checks) {
            checks.issue("bom_unavailable", &path, format!("{e:#}"));
        }
    }
    for (subject, quantities) in &inv.cuts {
        let path = format!("cuts/{subject}.csv");
        let validate = || -> Result<BTreeMap<&str, Value>> {
            quantities
                .iter()
                .map(|(&id, &qty)| {
                    let spec = evaluated_spec(p, parts[id])?;
                    Ok((id, crate::fabrication::member_cut_row(p, &spec, id, qty)?))
                })
                .collect()
        };
        if let Err(e) = validate().and_then(|rows| table(dir, &path, hashes, rows, checks)) {
            checks.issue("cut_schedule_unavailable", &path, format!("{e:#}"));
        }
    }
}
