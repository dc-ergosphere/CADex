use super::{COLUMNS, Definition, vec3};
use crate::project::{self, Project};
use anyhow::{Context, Result, ensure};
use cadrum::DVec3;
use csv::StringRecord;
use serde_json::Value;
use std::collections::BTreeSet;

fn scalar(row: &StringRecord, i: usize) -> Result<f64> {
    let v: f64 = row[i]
        .parse()
        .with_context(|| format!("Missing number in column {}", COLUMNS[i]))?;
    ensure!(v.is_finite(), "Nonfinite value in {}", COLUMNS[i]);
    Ok(v)
}
fn vector(row: &StringRecord, i: usize) -> Result<DVec3> {
    Ok(DVec3::new(
        scalar(row, i)?,
        scalar(row, i + 1)?,
        scalar(row, i + 2)?,
    ))
}

/// Establish coordinate semantics and internal consistency without running CAD
/// operations when inspecting an untrusted archived project.
pub(crate) fn audit_csv(p: &Project, spec: &Value, bytes: &[u8]) -> Result<()> {
    let subject = spec["ref"].as_str().context("Missing setup subject")?;
    let root = p
        .parts
        .iter()
        .chain(&p.assemblies)
        .find(|v| v["id"] == subject)
        .context("Unknown setup subject")?;
    let evaluated = project::evaluated_spec(p, root)?;
    let params = &evaluated["parameters"];
    let d: Definition = serde_json::from_value(crate::parameters::substitute(spec, params)?)?;
    let zero = vec3(&d.origin, params)?;
    let z = vec3(&d.outward, params)?
        .try_normalize()
        .context("Invalid setup Z")?;
    let x = vec3(&d.x_direction, params)?
        .try_normalize()
        .context("Invalid setup X")?;
    let mut reader = csv::Reader::from_reader(bytes);
    let headers = reader.headers()?;
    let threaded = headers
        .iter()
        .eq(COLUMNS.into_iter().chain(super::THREAD_COLUMNS));
    ensure!(
        threaded || headers.iter().eq(COLUMNS),
        "Unexpected hole-map CSV columns"
    );
    let mut rows = reader.records();
    let datum = rows.next().context("Missing machine datum row")??;
    ensure!(
        &datum[0] == "datum" && datum.iter().skip(19).all(str::is_empty),
        "Invalid machine datum row"
    );
    let key = super::number(spec)?;
    let path = d.occurrence.as_deref().unwrap_or(subject);
    for (i, s) in [
        (1, d.id.as_str()),
        (2, key),
        (3, subject),
        (4, path),
        (5, "mm"),
        (6, "into part along -Z"),
    ] {
        ensure!(&datum[i] == s, "Incorrect setup CSV {}", COLUMNS[i]);
    }
    // The measured normal may differ from the requested direction by the face
    // selection tolerance. Validate the actual orthonormal chart before
    // comparing its directions with the authored vectors.
    let measured_z = vector(&datum, 16)?;
    ensure!(
        (measured_z.length() - 1.).abs() < 2e-9 && measured_z.distance(z) < 1.02e-7,
        "Measured setup normal differs from authored outward direction"
    );
    let z = measured_z.normalize();
    ensure!(
        x.dot(z).abs() <= 1.02e-7,
        "Invalid authored setup X direction"
    );
    let y = z.cross(x).normalize();
    let x = y.cross(z);
    for (col, expected) in [(7, zero), (10, x), (13, y)] {
        ensure!(
            vector(&datum, col)?.distance(expected) < 1e-7,
            "Setup frame differs from its authored coordinates"
        );
    }
    let mut seen = BTreeSet::new();
    let mut marked = BTreeSet::new();
    let mut previous: Option<StringRecord> = None;
    let complete = |row: &StringRecord| -> Result<()> {
        if matches!(&row[27], "through" | "blind_flat" | "blind_point") {
            ensure!(
                (scalar(row, 28)? - scalar(row, 32)?).abs() < 1e-7,
                "Hole depth disagrees with final stage"
            );
        }
        Ok(())
    };
    for row in rows {
        let row = row?;
        ensure!(
            row.iter()
                .skip(1)
                .take(18)
                .eq(datum.iter().skip(1).take(18)),
            "Inconsistent coordinate frame between rows"
        );
        if &row[0] == "thread" {
            let previous = previous
                .as_ref()
                .context("Thread row must follow its measured hole")?;
            ensure!(
                threaded
                    && row
                        .iter()
                        .skip(19)
                        .take(10)
                        .eq(previous.iter().skip(19).take(10))
                    && row.iter().skip(29).take(8).all(str::is_empty),
                "Thread association differs from the measured opening"
            );
            ensure!(
                marked.insert(row[37].to_owned()),
                "Repeated thread declaration in chart"
            );
            crate::threads::audit_row(p, subject, path, &row)?;
            continue;
        }
        ensure!(
            row.iter().skip(37).all(str::is_empty),
            "Thread metadata requires a thread row"
        );
        if &row[0] != "hole" {
            ensure!(
                matches!(
                    &row[0],
                    "external_boss"
                        | "annular_recess"
                        | "blocked_approach"
                        | "unrecognized_opening"
                ) && !row[36].is_empty(),
                "Unexpected omitted opening"
            );
            if let Some(old) = previous.take() {
                complete(&old)?;
            }
            continue;
        }
        ensure!(!row[19].is_empty(), "Missing indexed hole label");
        scalar(&row, 20)?;
        scalar(&row, 21)?;
        let has_axis = row.iter().skip(22).take(3).any(|v| !v.is_empty());
        if has_axis {
            ensure!(
                vector(&row, 22)?.distance(-z) < 1.02e-7,
                "Hole axis disagrees with setup Z"
            );
        }
        ensure!(scalar(&row, 25)? > 0., "Invalid entry diameter");
        let finished = matches!(&row[27], "through" | "blind_flat" | "blind_point");
        ensure!(
            finished || matches!(&row[27], "unknown" | "interrupted"),
            "Invalid hole termination"
        );
        ensure!(
            finished || (!row[36].is_empty() && row[28].is_empty()),
            "Unresolved hole requires a reason and an unknown total depth"
        );
        let ordinal = if row[29].is_empty() {
            0
        } else {
            row[29].parse::<usize>()?
        };
        if previous.as_ref().is_some_and(|p| p[19] == row[19]) {
            let last = previous.as_ref().unwrap();
            ensure!(
                ordinal == last[29].parse::<usize>()? + 1
                    && row
                        .iter()
                        .skip(19)
                        .take(10)
                        .eq(last.iter().skip(19).take(10))
                    && (scalar(&row, 31)? - scalar(last, 32)?).abs() < 1e-7,
                "Inconsistent successive bore stages"
            );
        } else {
            if let Some(old) = previous.as_ref() {
                complete(old)?;
            }
            ensure!(seen.insert(row[19].to_owned()), "Duplicate hole label");
            ensure!(
                row[19] == format!("H{}", seen.len()),
                "Invalid hole sequence"
            );
            ensure!(
                ordinal <= 1 && (ordinal == 0 || scalar(&row, 31)?.abs() < 1e-7),
                "First stage must start at depth zero"
            );
            if ordinal == 1 {
                ensure!(
                    (scalar(&row, 25)? - scalar(&row, 33)?).abs() < 1e-7,
                    "Incorrect entry diameter"
                );
            }
        }
        if ordinal > 0 {
            ensure!(has_axis, "A measured stage requires a measured axis");
            let from = scalar(&row, 31)?;
            let to = scalar(&row, 32)?;
            let a = scalar(&row, 33)?;
            let b = scalar(&row, 34)?;
            ensure!(
                to > from && a > 0. && b >= 0.,
                "Invalid measured stage interval"
            );
            match &row[30] {
                "cylinder" => ensure!(
                    (a - b).abs() < 1e-7 && row[35].is_empty(),
                    "Inconsistent cylindrical stage"
                ),
                "cone" => {
                    let angle = scalar(&row, 35)?;
                    let (sin, cos) = (angle.to_radians() / 2.).sin_cos();
                    let perpendicular_error = (a - b).abs() * cos / 2. - (to - from) * sin;
                    ensure!(
                        angle > 0. && angle < 180. && perpendicular_error.abs() <= 1.0e-5,
                        "Inconsistent conical stage"
                    );
                }
                _ => anyhow::bail!("Unknown measured stage geometry"),
            }
        } else {
            ensure!(!finished, "Completed hole has no measured stages");
        }
        previous = Some(row);
    }
    if let Some(row) = previous {
        complete(&row)?;
    }
    Ok(())
}
