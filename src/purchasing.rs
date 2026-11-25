//! External ordering identities and the assembly boundaries used for procurement.
use crate::project::{Model, id};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    io::{BufWriter, Write},
};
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
    pub(crate) fn from_definition(definition: &Value) -> Result<Option<Self>> {
        let Some(metadata) = definition.get("purchase") else {
            return Ok(None);
        };
        let name = id(definition)?;
        ensure!(metadata.is_object(), "{name}.purchase must be an object");
        ensure!(
            metadata.get("source_url").is_none_or(Value::is_string),
            "{name}.purchase.source_url must be a string"
        );
        for field in ["manufacturer", "part_number", "description"] {
            let text = metadata[field].as_str().with_context(|| {
                format!("{name}.purchase.{field} is required and must be a string")
            })?;
            ensure!(
                !text.trim().is_empty(),
                "{name}.purchase.{field} must contain text"
            );
            ensure!(
                text.chars().all(|c| !c.is_control()
                    || (field == "description" && matches!(c, '\r' | '\n' | '\t'))),
                "{name}.purchase.{field} contains an invalid control character"
            );
        }
        let purchase: Self =
            serde_json::from_value(metadata.clone()).with_context(|| format!("{name}.purchase"))?;
        if let Some(source) = &purchase.source_url {
            let url = URI::try_from(source.as_str())
                .with_context(|| format!("Invalid {name}.purchase.source_url"))?;
            ensure!(
                matches!(url.scheme(), Scheme::HTTP | Scheme::HTTPS)
                    && url
                        .authority()
                        .is_some_and(|a| !a.host().to_string().is_empty()),
                "{name}.purchase.source_url must be an absolute HTTP or HTTPS URL with a host"
            );
        }
        Ok(Some(purchase))
    }
}

/// A procurement item can enclose several physical leaves at a single installation path.
pub(crate) struct Order<'a> {
    pub quantities: BTreeMap<&'a str, usize>,
    references: BTreeMap<String, &'a str>,
}

impl<'a> Order<'a> {
    pub fn for_object(model: &'a Model, root: &'a str) -> Result<Self> {
        let mut quantities = BTreeMap::new();
        let mut references = BTreeMap::new();
        let mut pending = vec![(String::new(), root)];
        while let Some((path, name)) = pending.pop() {
            let children = model.children(name)?;
            if children.is_empty() || model.purchases().contains_key(name) {
                *quantities.entry(name).or_default() += 1;
                references.insert(path, name);
            } else {
                for child in children {
                    let child_path = if path.is_empty() {
                        child.path.clone()
                    } else {
                        format!("{path}/{}", child.path)
                    };
                    pending.push((child_path, child.reference.as_str()));
                }
            }
        }
        Ok(Self {
            quantities,
            references,
        })
    }

    pub fn reference_at(&self, leaf_path: &str) -> Result<&str> {
        let mut path = leaf_path;
        loop {
            if let Some(reference) = self.references.get(path) {
                return Ok(reference);
            }
            ensure!(
                !path.is_empty(),
                "No procurement item contains occurrence {leaf_path}"
            );
            path = path.rsplit_once('/').map_or("", |(parent, _)| parent);
        }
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
