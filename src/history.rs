//! Content-addressed copies of previous project bytes. Current design data and
//! its revision history share a directory so a workspace can move as a unit.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};
use tempfile::NamedTempFile;

fn folder(project: &Path) -> PathBuf {
    project
        .canonicalize()
        .unwrap_or_else(|_| project.to_owned())
        .with_added_extension("cadex-history")
}
fn key(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

pub fn read(project: &Path, revision: &str) -> Result<Vec<u8>> {
    ensure!(key(revision), "Expected a lowercase SHA-256 revision");
    let data = fs::read(folder(project).join(revision))
        .with_context(|| format!("Reading snapshot {revision}"))?;
    ensure!(digest(&data) == revision, "Snapshot checksum mismatch");
    Ok(data)
}

/// Called with the project writer lock held and the previous bytes verified.
pub fn remember(project: &Path, revision: &str, data: &[u8]) -> Result<()> {
    ensure!(key(revision), "Invalid snapshot revision");
    let dir = folder(project);
    fs::create_dir_all(&dir)?;
    let dest = dir.join(revision);
    if dest.try_exists()? {
        read(project, revision)?;
        return Ok(());
    }
    let mut tmp = NamedTempFile::new_in(&dir)?;
    tmp.write_all(data)?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(dest)?;
    Ok(())
}

pub fn list(project: &Path) -> Result<Value> {
    let current = match fs::read(project) {
        Ok(bytes) => Some(digest(&bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    let dir = folder(project);
    let mut items = vec![];
    if dir.try_exists()? {
        for entry in fs::read_dir(dir)? {
            let e = entry?;
            let name = e.file_name().to_string_lossy().into_owned();
            if !key(&name) || !e.file_type()?.is_file() {
                continue;
            }
            let meta = e.metadata()?;
            let time = meta
                .modified()?
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis();
            items.push((
                time,
                json!({"revision":name,"bytes":meta.len(),"saved_unix_ms":time}),
            ));
        }
    }
    items.sort_by_key(|(time, _)| std::cmp::Reverse(*time));
    Ok(json!({"current":current,"snapshots":items.into_iter().map(|(_,v)|v).collect::<Vec<_>>()}))
}
