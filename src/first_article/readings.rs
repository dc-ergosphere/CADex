use super::{Characteristic, Plan};
use crate::exact_decimal::{decimal, parse_decimal};
use anyhow::{Context, Result, ensure};
use num_rational::BigRational;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
};

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    record: String,
    source_revision: String,
    drawing: String,
    drawing_number: String,
    drawing_revision: String,
    article: String,
    inspector: String,
    characteristic: String,
    description: String,
    provenance: String,
    method: String,
    unit: String,
    nominal: String,
    lower_limit: String,
    upper_limit: String,
    reading: String,
}
impl Row {
    fn header(p: &Plan) -> Self {
        Self {
            record: "form".into(),
            source_revision: p.source_revision.clone(),
            drawing: p.drawing.clone(),
            drawing_number: p.number.clone(),
            drawing_revision: p.drawing_revision.clone(),
            ..Default::default()
        }
    }
    fn characteristic(p: &Plan, c: &Characteristic) -> Self {
        Self {
            record: "characteristic".into(),
            characteristic: c.id.clone(),
            description: c.description.clone(),
            provenance: c.provenance.into(),
            method: c.method.clone(),
            unit: c.unit.into(),
            nominal: c.printed_nominal.clone(),
            lower_limit: c.lower_limit.to_string(),
            upper_limit: c.upper_limit.to_string(),
            ..Self::header(p)
        }
    }
}

pub(super) fn template(plan: &Plan) -> Result<Vec<u8>> {
    let mut csv = csv::Writer::from_writer(Vec::new());
    csv.serialize(Row::header(plan))?;
    for c in &plan.characteristics {
        csv.serialize(Row::characteristic(plan, c))?
    }
    Ok(csv.into_inner()?)
}

/// Retain every supplied decimal digit when checking an inclusive boundary.
fn measured(text: &str) -> Result<(BigRational, f64)> {
    let s = text.trim();
    ensure!(
        !s.is_empty() && s.len() <= 100,
        "Expected a finite decimal reading (up to 100 characters)"
    );
    let value = s.parse::<f64>().context("Expected a decimal reading")?;
    ensure!(value.is_finite(), "Reading must be finite");
    let exact = parse_decimal(s).context("Invalid reading digits or exponent")?;
    Ok((exact, value))
}
fn same_number(text: &str, expected: f64) -> bool {
    measured(text).is_ok_and(|(n, _)| n == decimal(expected))
}

struct RecordedInput<R> {
    input: R,
    digest: Sha256,
}
impl<R: Read> Read for RecordedInput<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let count = self.input.read(buf)?;
        self.digest.update(&buf[..count]);
        Ok(count)
    }
}
pub(super) fn evaluate(plan: &Plan, input: impl Read) -> Result<Value> {
    let mut reader = csv::Reader::from_reader(RecordedInput {
        input,
        digest: Sha256::new(),
    });
    let fields: BTreeSet<_> = [
        "record",
        "source_revision",
        "drawing",
        "drawing_number",
        "drawing_revision",
        "article",
        "inspector",
        "characteristic",
        "description",
        "provenance",
        "method",
        "unit",
        "nominal",
        "lower_limit",
        "upper_limit",
        "reading",
    ]
    .into();
    let supplied = reader.headers()?;
    ensure!(
        supplied.len() == fields.len()
            && supplied.iter().all(|s| fields.contains(s))
            && supplied.iter().collect::<BTreeSet<_>>().len() == fields.len(),
        "CSV headers differ from the issued measurement template"
    );
    let requested: BTreeMap<_, _> = plan
        .characteristics
        .iter()
        .map(|c| (c.id.as_str(), c))
        .collect();
    let mut given = BTreeMap::new();
    let mut identity = None;
    for (i, row) in reader.deserialize::<Row>().enumerate() {
        let row = row.with_context(|| format!("Invalid measurement CSV row {}", i + 2))?;
        ensure!(
            row.source_revision == plan.source_revision,
            "Stale source revision in CSV row {}: expected {}, found {}. Issue a form for the current source",
            i + 2,
            plan.source_revision,
            row.source_revision
        );
        ensure!(
            row.drawing == plan.drawing
                && row.drawing_number == plan.number
                && row.drawing_revision == plan.drawing_revision,
            "CSV row {} identifies a different drawing or drawing revision",
            i + 2
        );
        match row.record.as_str() {
            "form" => {
                ensure!(identity.is_none(), "Repeated form identity row");
                ensure!(
                    [
                        &row.characteristic,
                        &row.reading,
                        &row.nominal,
                        &row.lower_limit,
                        &row.upper_limit,
                        &row.unit,
                        &row.description,
                        &row.method,
                        &row.provenance
                    ]
                    .iter()
                    .all(|v| v.is_empty()),
                    "Form identity row contains a reading or characteristic fields"
                );
                identity = Some((row.article, row.inspector));
            }
            "characteristic" => {
                ensure!(
                    row.article.is_empty() && row.inspector.is_empty(),
                    "Place article and inspector identity in the form row"
                );
                let c = requested
                    .get(row.characteristic.as_str())
                    .with_context(|| format!("Unknown characteristic {}", row.characteristic))?;
                ensure!(
                    row.unit == c.unit
                        && row.description == c.description
                        && row.method == c.method
                        && row.provenance == c.provenance
                        && same_number(&row.nominal, c.nominal)
                        && same_number(&row.lower_limit, c.lower_limit)
                        && same_number(&row.upper_limit, c.upper_limit),
                    "Characteristic {} metadata, units, nominal or limits differ from the issued drawing",
                    c.id
                );
                ensure!(
                    given.insert(row.characteristic, row.reading).is_none(),
                    "Duplicate reading for {}",
                    c.id
                );
            }
            _ => anyhow::bail!("Unknown CSV record type {:?} at row {}", row.record, i + 2),
        }
    }
    let (article, inspector) =
        identity.context("CSV is missing its form identity and source revision")?;
    let (mut inside, mut outside, mut missing) = (0usize, 0usize, 0usize);
    let mut results = Vec::new();
    for c in &plan.characteristics {
        let mut row = serde_json::to_value(c)?;
        let raw = given.get(&c.id).map(String::as_str).unwrap_or("").trim();
        if raw.is_empty() {
            missing += 1;
            row["status"] = json!("missing");
            row["reading"] = Value::Null;
        } else {
            let (v, n) = measured(raw).with_context(|| format!("Invalid reading for {}", c.id))?;
            let side = if v < decimal(c.lower_limit) {
                Some("low")
            } else if v > decimal(c.upper_limit) {
                Some("high")
            } else {
                None
            };
            if side.is_some() {
                outside += 1;
            } else {
                inside += 1;
            }
            row["status"] = json!(if side.is_some() {
                "out_of_tolerance"
            } else {
                "in_tolerance"
            });
            row["reading"] = json!(n);
            row["reading_text"] = json!(raw);
            if let Some(s) = side {
                row["side"] = json!(s)
            }
        }
        results.push(row);
    }
    Ok(
        json!({"passed":outside==0 && missing==0,"source_revision":plan.source_revision,"record_sha256":format!("{:x}",reader.into_inner().digest.finalize()),
        "drawing":plan.drawing,"number":plan.number,"drawing_revision":plan.drawing_revision,
        "article":article,"inspector":inspector,"in_tolerance":inside,"out_of_tolerance":outside,"missing":missing,
        "characteristics":results}),
    )
}
