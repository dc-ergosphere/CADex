//! A named configuration overlays parameter definitions on one editable master.
use crate::project::{Project, validate_id};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Configuration {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extends: Option<String>,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub parameters: Map<String, Value>,
}

#[derive(Serialize)]
pub struct Resolved {
    /// Names are listed from the least specific to the most specific.
    pub inheritance: Vec<String>,
    pub overrides: Map<String, Value>,
    pub resolved_parameters: Value,
}

impl Resolved {
    pub fn project(&self, master: &Project) -> Project {
        // A derived expression must remain editable after taking a snapshot.
        let mut child = master.clone();
        child.parameters.extend(self.overrides.clone());
        child.configurations.clear();
        child
    }
}

pub fn catalog(master: &Project) -> Result<BTreeMap<String, Resolved>> {
    let mut complete = BTreeMap::<String, Resolved>::new();
    let mut portable = BTreeSet::new();
    for (name, variant) in &master.configurations {
        validate_id(name).with_context(|| format!("Configuration {name}"))?;
        ensure!(
            portable.insert(name.to_ascii_lowercase()),
            "Configuration names collide on a case-insensitive filesystem: {name}"
        );
        for key in variant.parameters.keys() {
            ensure!(
                master.parameters.contains_key(key),
                "Configuration {name} overrides undeclared master parameter {key}"
            );
        }
    }
    // Resolve each ancestor once, including forward references. An iterative
    // chain avoids recursive calls for a deep design family.
    for name in master.configurations.keys() {
        let mut pending = vec![];
        let mut visited = BTreeSet::new();
        let mut parent = Some(name.as_str());
        while let Some(current) = parent {
            if complete.contains_key(current) {
                break;
            }
            ensure!(
                visited.insert(current),
                "Configuration inheritance cycle at {current} while resolving {name}"
            );
            let spec = master.configurations.get(current).with_context(|| {
                format!("Configuration {name} inherits unknown configuration {current}")
            })?;
            pending.push((current, spec));
            parent = spec.extends.as_deref();
        }
        for (current, spec) in pending.into_iter().rev() {
            let base = spec.extends.as_ref().map(|parent| &complete[parent]);
            let mut inheritance = base.map(|v| v.inheritance.clone()).unwrap_or_default();
            let mut overrides = base.map(|v| v.overrides.clone()).unwrap_or_default();
            inheritance.push(current.into());
            overrides.extend(spec.parameters.clone());
            let mut definitions = master.parameters.clone();
            definitions.extend(overrides.clone());
            let resolved_parameters =
                crate::parameters::resolve(&Map::new(), Some(&Value::Object(definitions)))
                    .with_context(|| format!("Parameters of configuration {current}"))?;
            complete.insert(
                current.into(),
                Resolved {
                    inheritance,
                    overrides,
                    resolved_parameters,
                },
            );
        }
    }
    Ok(complete)
}
