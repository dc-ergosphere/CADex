//! First-article forms and operator-supplied readings bound to one issued drawing.
mod readings;
use crate::{
    drawings,
    exact_decimal::decimal,
    project::{self, Model, Project},
};
use anyhow::{Context, Result, ensure};
use num_traits::ToPrimitive;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fs, path::Path};

pub(crate) fn check_locations(spec: &Value) -> std::result::Result<(), String> {
    for (key, items) in spec.as_object().into_iter().flatten() {
        if ["dimensions", "radial_dimensions", "angular_dimensions"].contains(&key.as_str()) {
            continue;
        }
        if key == "inspection"
            || items
                .as_array()
                .is_some_and(|items| items.iter().any(|r| r.get("inspection").is_some()))
        {
            return Err(format!(
                "Inspection characteristics must belong to a linear, radial or angular dimension; found one in {key}"
            ));
        }
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Definition {
    id: String,
    description: String,
    lower_deviation: f64,
    upper_deviation: f64,
    #[serde(default)]
    method: String,
}

#[derive(Clone, Serialize)]
pub struct Characteristic {
    pub id: String,
    pub description: String,
    pub method: String,
    pub kind: String,
    pub view: String,
    pub unit: &'static str,
    pub provenance: &'static str,
    /// The resolved geometric or projected value before the drawing's precision is applied.
    pub resolved_value: f64,
    pub nominal: f64,
    pub printed_nominal: String,
    pub lower_deviation: f64,
    pub upper_deviation: f64,
    pub lower_limit: f64,
    pub upper_limit: f64,
}
impl Characteristic {
    pub(crate) fn from_dimension(
        node: &Value,
        kind: &str,
        value: f64,
        precision: usize,
        view: &str,
    ) -> Result<Option<Self>> {
        let Some(tag) = node.get("inspection") else {
            return Ok(None);
        };
        ensure!(
            node.get("tolerance").is_none() && node.get("fit").is_none(),
            "An inspection characteristic prints its numeric deviations; remove the separate tolerance or fit"
        );
        project::id(tag).context("Invalid inspection characteristic id")?;
        let d: Definition =
            serde_json::from_value(tag.clone()).context("Invalid inspection specification")?;
        ensure!(
            !d.description.trim().is_empty()
                && !d.description.chars().any(char::is_control)
                && !d.method.chars().any(char::is_control),
            "Inspection {} needs a printable description and method",
            d.id
        );
        ensure!(
            d.lower_deviation.is_finite()
                && d.upper_deviation.is_finite()
                && d.lower_deviation <= d.upper_deviation,
            "Inspection {} lower deviation exceeds upper deviation or is nonfinite",
            d.id
        );
        let printed_nominal = format!("{value:.precision$}");
        let nominal: f64 = printed_nominal.parse()?;
        // Decimal limits follow the nominal displayed on this print, including its precision.
        let limit = |dev: f64| -> Result<f64> {
            let exact = decimal(nominal) + decimal(dev);
            let n = exact
                .to_f64()
                .context("Inspection limit exceeds numeric range")?;
            ensure!(
                n.is_finite() && decimal(n) == exact,
                "Inspection limit cannot be represented faithfully in the numeric form. Reduce excessive significant digits"
            );
            Ok(n)
        };
        Ok(Some(Self {
            id: d.id,
            description: d.description,
            method: d.method,
            kind: kind.into(),
            view: view.into(),
            unit: if kind == "angular" { "deg" } else { "mm" },
            provenance: if matches!(kind, "radius" | "diameter") {
                "native cylindrical face"
            } else {
                "drawing projection"
            },
            resolved_value: value,
            nominal,
            printed_nominal,
            lower_deviation: d.lower_deviation,
            upper_deviation: d.upper_deviation,
            lower_limit: limit(d.lower_deviation)?,
            upper_limit: limit(d.upper_deviation)?,
        }))
    }
    pub(crate) fn annotation(&self) -> String {
        format!(
            " {:+}/{:+} [{}]",
            self.upper_deviation, self.lower_deviation, self.id
        )
    }
}

#[derive(Serialize)]
pub struct Plan {
    pub source_revision: String,
    pub drawing: String,
    pub number: String,
    pub drawing_revision: String,
    pub subject: String,
    pub title: String,
    pub characteristics: Vec<Characteristic>,
}
fn issued(
    p: &Project,
    m: &Model,
    drawing: &str,
    revision: &str,
) -> Result<(Plan, drawings::PreparedSheet)> {
    let spec = p
        .drawings
        .iter()
        .find(|d| d["id"] == drawing)
        .with_context(|| format!("Unknown drawing {drawing:?}"))?;
    let sheet = drawings::project_sheet(p, m, spec)?;
    sheet.validate_formats().map_err(anyhow::Error::msg)?;
    let spec = project::resolve_drawing(p, spec)?;
    let chars = sheet.characteristics();
    ensure!(
        !chars.is_empty(),
        "Drawing {drawing} has no declared inspection characteristics"
    );
    let plan = Plan {
        source_revision: revision.into(),
        drawing: drawing.into(),
        number: spec["number"].as_str().unwrap_or(drawing).into(),
        drawing_revision: spec["revision"].as_str().unwrap_or("-").into(),
        subject: spec["ref"]
            .as_str()
            .context("Missing drawing subject")?
            .into(),
        title: spec["title"]
            .as_str()
            .or_else(|| spec["ref"].as_str())
            .unwrap_or(drawing)
            .into(),
        characteristics: chars.to_vec(),
    };
    Ok((plan, sheet))
}
pub fn form(
    p: &Project,
    m: &Model,
    drawing: &str,
    revision: &str,
    source: &[u8],
    output: &Path,
) -> Result<Value> {
    ensure!(
        match fs::symlink_metadata(output) {
            Ok(_) => false,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
            Err(e) => return Err(e.into()),
        },
        "Choose a new inspection form directory"
    );
    let (plan, sheet) = issued(p, m, drawing, revision)?;
    let pdf = drawings::inspection_form::render(&plan)?;
    let template = readings::template(&plan)?;
    let parent = output
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let temp = tempfile::tempdir_in(parent)?;
    fs::write(temp.path().join("inspection.pdf"), pdf)?;
    fs::write(temp.path().join("readings.csv"), template)?;
    fs::write(temp.path().join("design.json"), source)?;
    sheet
        .write(&temp.path().join("drawing.pdf"))
        .map_err(anyhow::Error::msg)?;
    fs::rename(temp.path(), output).context("Publishing inspection form directory")?;
    Ok(
        json!({"output":output,"plan":plan,"files":["design.json","drawing.pdf","inspection.pdf","readings.csv"]}),
    )
}
pub fn report(
    p: &Project,
    m: &Model,
    drawing: &str,
    revision: &str,
    record: &Path,
) -> Result<Value> {
    let (plan, _) = issued(p, m, drawing, revision)?;
    let file = fs::File::open(record)
        .with_context(|| format!("Opening measurement record {}", record.display()))?;
    readings::evaluate(&plan, file)
}
