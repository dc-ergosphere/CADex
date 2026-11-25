use crate::parts::value;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Map, Value, json};

/// Resolve an unordered set of parameter definitions against its parent scope.
/// Work from numeric leaves upward so forward references are supported.
pub fn resolve(parent: &Map<String, Value>, local: Option<&Value>) -> Result<Value> {
    let mut numbers = parent.clone();
    let Some(definitions) = local else {
        return Ok(Value::Object(numbers));
    };
    let mut pending = definitions
        .as_object()
        .context("Expected parameter definitions object")?
        .clone();
    for name in pending.keys() {
        ensure!(
            name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
            "Invalid parameter name {name:?}"
        );
        numbers.remove(name);
    }
    let mut resolved = Value::Object(numbers);
    while !pending.is_empty() {
        let before = pending.len();
        let mut failures = vec![];
        pending.retain(|k, expr| match value(expr, &resolved) {
            Ok(result) => {
                resolved[k] = json!(result);
                false
            }
            Err(e) => {
                failures.push(format!("{k}: {e}"));
                true
            }
        });
        if before == pending.len() {
            bail!(
                "Unresolved parameters (invalid expression, missing reference or cycle): {}",
                failures.join(", ")
            )
        }
    }
    Ok(resolved)
}

pub fn substitute(node: &Value, params: &Value) -> Result<Value> {
    match node {
        Value::Object(map) if map.contains_key("expr") => {
            ensure!(
                map.len() == 1,
                "An expression object must contain only expr"
            );
            Ok(json!(value(&node["expr"], params)?))
        }
        Value::Object(map) => Ok(Value::Object(
            map.iter()
                .map(|(k, v)| Ok((k.clone(), substitute(v, params)?)))
                .collect::<Result<_>>()?,
        )),
        Value::Array(seq) => Ok(Value::Array(
            seq.iter()
                .map(|v| substitute(v, params))
                .collect::<Result<_>>()?,
        )),
        value => Ok(value.clone()),
    }
}
