//! External ordering identities for geometrically defined parts.
use crate::project::id;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{BufWriter, Write};
use uriparse::{Scheme, URI};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Purchase {
    pub manufacturer: String,
    pub part_number: String,
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
}

impl Purchase {
    pub(crate) fn from_part(part: &Value) -> Result<Option<Self>> {
        let Some(metadata) = part.get("purchase") else {
            return Ok(None);
        };
        let name = id(part)?;
        ensure!(
            metadata.is_object(),
            "Part {name}.purchase must be an object"
        );
        ensure!(
            metadata.get("source_url").is_none_or(Value::is_string),
            "Part {name}.purchase.source_url must be a string"
        );
        for field in ["manufacturer", "part_number", "description"] {
            let text = metadata[field].as_str().with_context(|| {
                format!("Part {name}.purchase.{field} is required and must be a string")
            })?;
            ensure!(
                !text.trim().is_empty(),
                "Part {name}.purchase.{field} must contain text"
            );
            ensure!(
                text.chars().all(|c| !c.is_control()
                    || (field == "description" && matches!(c, '\r' | '\n' | '\t'))),
                "Part {name}.purchase.{field} contains an invalid control character"
            );
        }
        let purchase: Self = serde_json::from_value(metadata.clone())
            .with_context(|| format!("Part {name}.purchase"))?;
        if let Some(source) = &purchase.source_url {
            let url = URI::try_from(source.as_str())
                .with_context(|| format!("Invalid Part {name}.purchase.source_url"))?;
            ensure!(
                matches!(url.scheme(), Scheme::HTTP | Scheme::HTTPS)
                    && url
                        .authority()
                        .is_some_and(|a| !a.host().to_string().is_empty()),
                "Part {name}.purchase.source_url must be an absolute HTTP or HTTPS URL with a host"
            );
        }
        Ok(Some(purchase))
    }
}

/// Assemblies without purchased leaves keep the original two-column format.
pub fn write_bom_csv(writer: impl Write, rows: &[Value]) -> Result<()> {
    let mut writer = BufWriter::new(writer);
    let purchasing = rows.iter().any(|row| row.get("purchase").is_some());
    write!(writer, "ref,quantity")?;
    if purchasing {
        write!(writer, ",manufacturer,part_number,description,source_url")?;
    }
    writeln!(writer)?;
    for row in rows {
        write!(
            writer,
            "{},{}",
            row["ref"].as_str().context("Missing BOM ref")?,
            row["quantity"].as_u64().context("Missing BOM quantity")?
        )?;
        if purchasing {
            for field in ["manufacturer", "part_number", "description", "source_url"] {
                write!(writer, ",")?;
                if let Some(text) = row["purchase"][field].as_str() {
                    write!(writer, "\"{}\"", text.replace('"', "\"\""))?;
                }
            }
        }
        writeln!(writer)?;
    }
    writer.flush()?;
    Ok(())
}
