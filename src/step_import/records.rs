//! A Part 21 index for following references. B-rep records are copied verbatim
//! into per-definition STEP assets and interpreted by OCCT.
use anyhow::{Context, Result, bail, ensure};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

pub type Id = u64;
pub fn id(s: &str) -> Result<Id> {
    Ok(s.trim()
        .strip_prefix('#')
        .context("Expected STEP reference")?
        .parse()?)
}

/// Replace comments with whitespace without touching strings containing comment delimiters.
pub fn clean(bytes: &[u8]) -> Result<String> {
    let mut data = bytes.to_vec();
    let mut quoted = false;
    let mut i = 0;
    while i < data.len() {
        if data[i] == b'\'' {
            quoted = !quoted;
            i += 1;
            continue;
        }
        if !quoted && data.get(i..i + 2) == Some(b"/*") {
            let start = i;
            let end = data[i + 2..]
                .windows(2)
                .position(|x| x == b"*/")
                .context("Unterminated STEP comment")?
                + i
                + 4;
            data[start..end].fill(b' ');
            i = end;
        } else {
            i += 1;
        }
    }
    ensure!(!quoted, "Unterminated STEP string");
    Ok(String::from_utf8(data)?)
}

fn outside(s: &str) -> impl Iterator<Item = (usize, u8)> + '_ {
    let mut quote = false;
    s.bytes().enumerate().filter(move |(_, b)| {
        if *b == b'\'' {
            quote = !quote;
            false
        } else {
            !quote
        }
    })
}

pub fn label(s: &str) -> Result<String> {
    if s == "$" {
        return Ok(String::new());
    }
    let mut src = s
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
        .context("Expected STEP string")?;
    let mut out = String::new();
    while !src.is_empty() {
        if let Some(rest) = src.strip_prefix("''") {
            out.push('\'');
            src = rest;
            continue;
        }
        if let Some(rest) = src.strip_prefix("\\\\") {
            out.push('\\');
            src = rest;
            continue;
        }
        let width = if src.starts_with("\\X2\\") {
            4
        } else if src.starts_with("\\X4\\") {
            8
        } else {
            0
        };
        if width > 0 {
            let (hex, rest) = src[4..]
                .split_once("\\X0\\")
                .context("Unterminated STEP Unicode escape")?;
            ensure!(
                hex.is_ascii() && hex.len() % width == 0,
                "Invalid STEP Unicode label"
            );
            let codes = hex
                .as_bytes()
                .chunks(width)
                .map(|n| u32::from_str_radix(std::str::from_utf8(n).unwrap(), 16))
                .collect::<Result<Vec<_>, _>>()?;
            if width == 4 {
                out.push_str(&String::from_utf16(
                    &codes.into_iter().map(|n| n as u16).collect::<Vec<_>>(),
                )?);
            } else {
                for c in codes {
                    out.push(char::from_u32(c).context("Invalid STEP codepoint")?);
                }
            }
            src = rest;
            continue;
        }
        let c = src.chars().next().unwrap();
        ensure!(c != '\\', "Unsupported STEP label escape");
        out.push(c);
        src = &src[c.len_utf8()..];
    }
    Ok(out)
}

pub fn list(group: &str) -> Result<Vec<&str>> {
    let args = group
        .trim()
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .context("Expected STEP parameter list")?;
    if args.trim().is_empty() {
        return Ok(vec![]);
    }
    let mut items = vec![];
    let mut depth = 0i32;
    let mut pos = 0;
    for (i, c) in outside(args) {
        match c {
            b'(' => depth += 1,
            b')' => depth -= 1,
            b',' if depth == 0 => {
                items.push(args[pos..i].trim());
                pos = i + 1;
            }
            _ => {}
        }
        ensure!(depth >= 0, "Invalid STEP parameter list");
    }
    ensure!(depth == 0, "Unbalanced STEP parameter list");
    items.push(args[pos..].trim());
    Ok(items)
}

pub struct Record<'a> {
    pub rhs: &'a str,
    pub kind: &'a str,
}
impl<'a> Record<'a> {
    pub fn args(&self, kind: &str) -> Result<Vec<&'a str>> {
        let mut src = self.rhs;
        if self.kind.is_empty() {
            src = src
                .strip_prefix('(')
                .and_then(|s| s.strip_suffix(')'))
                .context("Invalid complex STEP record")?;
        }
        while !src.trim().is_empty() {
            src = src.trim_start();
            let (name, tail) = src.split_once('(').context("Missing STEP argument list")?;
            let at = src.len() - tail.len() - 1;
            let mut depth = 0;
            let mut stop = None;
            for (i, b) in outside(&src[at..]) {
                if b == b'(' {
                    depth += 1;
                } else if b == b')' {
                    depth -= 1;
                    if depth == 0 {
                        stop = Some(at + i + 1);
                        break;
                    }
                }
            }
            let stop = stop.context("Unbalanced STEP entity")?;
            if name.trim() == kind {
                return list(&src[at..stop]);
            }
            src = &src[stop..];
        }
        bail!("Expected STEP entity {kind}")
    }
    pub fn refs(&self) -> Result<Vec<Id>> {
        outside(self.rhs)
            .filter(|(_, b)| *b == b'#')
            .map(|(i, _)| {
                let tail = &self.rhs[i + 1..];
                let n = tail.bytes().take_while(u8::is_ascii_digit).count();
                Ok(tail[..n].parse()?)
            })
            .collect()
    }
}

pub struct File<'a> {
    header: &'a str,
    records: BTreeMap<Id, Record<'a>>,
    by_kind: BTreeMap<&'a str, Vec<Id>>,
}
impl<'a> File<'a> {
    pub fn parse(src: &'a str) -> Result<Self> {
        let mut header = None;
        let mut done = false;
        let mut previous = 0;
        let mut records = BTreeMap::new();
        for (end, _) in outside(src).filter(|(_, b)| *b == b';') {
            let entry = src[previous..end].trim();
            previous = end + 1;
            if header.is_none() {
                if entry == "DATA" {
                    header = Some(&src[..end + 1]);
                }
                continue;
            }
            if entry == "ENDSEC" {
                done = true;
                break;
            }
            let (key, rhs) = entry
                .split_once('=')
                .context("Unsupported STEP data record")?;
            let rhs = rhs.trim();
            let kind = rhs.split_once('(').context("Invalid STEP entity")?.0.trim();
            ensure!(
                records.insert(id(key)?, Record { rhs, kind }).is_none(),
                "Repeated STEP entity id"
            );
        }
        ensure!(done, "No completed STEP DATA section");
        let mut by_kind = BTreeMap::<_, Vec<_>>::new();
        for (&id, record) in &records {
            by_kind.entry(record.kind).or_default().push(id);
        }
        Ok(Self {
            header: header.context("Missing STEP header")?,
            records,
            by_kind,
        })
    }
    pub fn get(&self, k: Id) -> Result<&Record<'a>> {
        self.records
            .get(&k)
            .with_context(|| format!("Missing STEP entity #{k}"))
    }
    pub fn of(&self, kind: &str) -> impl ExactSizeIterator<Item = Id> + '_ {
        self.by_kind
            .get(kind)
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .copied()
    }
    pub fn subset(
        &self,
        roots: impl IntoIterator<Item = Id>,
        replacements: &BTreeMap<Id, String>,
    ) -> Result<Vec<u8>> {
        let mut pending = roots.into_iter().collect::<Vec<_>>();
        pending.extend(self.of("APPLICATION_PROTOCOL_DEFINITION"));
        let mut included = BTreeSet::new();
        while let Some(k) = pending.pop() {
            if included.insert(k) {
                pending.extend(self.get(k)?.refs()?);
            }
        }
        let mut out = String::from(self.header);
        for k in included {
            let rhs = replacements
                .get(&k)
                .map(String::as_str)
                .unwrap_or(self.get(k)?.rhs);
            writeln!(out, "\n#{k} = {rhs};")?;
        }
        out.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
        Ok(out.into_bytes())
    }
}
