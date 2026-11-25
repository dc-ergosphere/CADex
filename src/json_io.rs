//! Parse each JSON object before converting it to project or command types.
//! serde_json::Value normally replaces the first value of a repeated key.
use crate::project::Project;
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Number, Value};
use std::fmt;

struct Unambiguous(Value);

struct JsonVisitor;

impl<'de> Visitor<'de> for JsonVisitor {
    type Value = Unambiguous;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("JSON with unique object keys")
    }
    fn visit_unit<E>(self) -> Result<Self::Value, E> {
        Ok(Unambiguous(Value::Null))
    }
    fn visit_bool<E>(self, v: bool) -> Result<Self::Value, E> {
        Ok(Unambiguous(v.into()))
    }
    fn visit_i64<E>(self, v: i64) -> Result<Self::Value, E> {
        Ok(Unambiguous(v.into()))
    }
    fn visit_u64<E>(self, v: u64) -> Result<Self::Value, E> {
        Ok(Unambiguous(v.into()))
    }
    fn visit_f64<E: de::Error>(self, v: f64) -> Result<Self::Value, E> {
        let number = Number::from_f64(v).ok_or_else(|| E::custom("Non-finite JSON number"))?;
        Ok(Unambiguous(Value::Number(number)))
    }
    fn visit_str<E>(self, v: &str) -> Result<Self::Value, E> {
        Ok(Unambiguous(Value::String(v.to_owned())))
    }
    fn visit_string<E>(self, v: String) -> Result<Self::Value, E> {
        Ok(Unambiguous(Value::String(v)))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<Self::Value, A::Error> {
        let mut map = Map::new();
        while let Some(key) = entries.next_key::<String>()? {
            if map.contains_key(&key) {
                return Err(de::Error::custom(format!("Duplicate JSON key {key:?}")));
            }
            map.insert(key, entries.next_value::<Unambiguous>()?.0);
        }
        Ok(Unambiguous(Value::Object(map)))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut entries: A) -> Result<Self::Value, A::Error> {
        let mut list = Vec::new();
        while let Some(value) = entries.next_element::<Unambiguous>()? {
            list.push(value.0);
        }
        Ok(Unambiguous(Value::Array(list)))
    }
}

impl<'de> Deserialize<'de> for Unambiguous {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(JsonVisitor)
    }
}

pub fn value(bytes: &[u8]) -> serde_json::Result<Value> {
    // PowerShell and some Windows editors write UTF-8 with a BOM.
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    Ok(serde_json::from_slice::<Unambiguous>(bytes)?.0)
}

pub fn project(bytes: &[u8]) -> serde_json::Result<Project> {
    serde_json::from_value(value(bytes)?)
}

pub fn project_bytes(project: &Project) -> serde_json::Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec_pretty(project)?;
    bytes.push(b'\n');
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_large_integers_nested_text_and_bom() {
        let source=b"\xef\xbb\xbf[18446744073709551615,-9223372036854775808,{\"a\":true,\"b\":null,\"c\":1.25,\"d\":\"snow\"}]";
        assert_eq!(
            value(source).unwrap(),
            serde_json::from_slice::<Value>(&source[3..]).unwrap()
        );
        assert!(value(b"true false").is_err());
    }
    #[test]
    fn detects_escaped_keys_in_nested_arrays_but_allows_sibling_reuse() {
        assert!(value(br#"[{"id":"one"},{"id":"two"}]"#).is_ok());
        let err = value(br#"{"features":[{"size":3,"\u0073ize":7}]}"#).unwrap_err();
        assert!(err.to_string().contains("Duplicate JSON key \"size\""));
    }
}
