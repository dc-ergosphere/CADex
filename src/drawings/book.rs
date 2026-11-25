//! Ordered factory books compiled directly from the same resolved vector sheets.
use super::{pdf, project_layout};
use crate::project::{self, Model, Project};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{BufWriter, Write},
    path::Path,
};

fn selected<'a>(p: &'a Project, requested: &[String]) -> Result<Vec<&'a Value>> {
    ensure!(!p.drawings.is_empty(), "Project has no drawings");
    let mut ids = BTreeMap::new();
    for drawing in &p.drawings {
        let id = project::id(drawing)?;
        ensure!(
            ids.insert(id, drawing).is_none(),
            "Duplicate drawing ID {id}"
        );
    }
    if requested.is_empty() {
        return Ok(p.drawings.iter().collect());
    }
    let mut seen = BTreeSet::new();
    requested
        .iter()
        .map(|id| {
            ensure!(seen.insert(id), "Drawing {id} selected more than once");
            ids.get(id.as_str())
                .copied()
                .with_context(|| format!("Unknown drawing {id}"))
        })
        .collect()
}

/// Atomically create a PDF with one page per selected drawing. An empty
/// selection uses the authored project order. Explicit IDs use caller order.
pub fn write_book(p: &Project, model: &Model, requested: &[String], path: &Path) -> Result<Value> {
    ensure!(
        path.extension()
            .and_then(|s| s.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf")),
        "Drawing book output must have a .pdf extension"
    );
    let selected = selected(p, requested)?;
    let count = selected.len();
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let mut temporary = tempfile::NamedTempFile::new_in(dir)?;
    let mut records = Vec::with_capacity(count);
    let pages = selected.into_iter().enumerate().map(|(index, drawing)| {
        let id = project::id(drawing)?;
        let page_number = index + 1;
        let (layout, spec) = project_layout(p, model, drawing)
            .with_context(|| format!("Drawing book page {page_number} ({id})"))?;
        let page = pdf::page(&layout)
            .map_err(anyhow::Error::msg)
            .with_context(|| format!("Drawing book page {page_number} ({id})"))?;
        records.push(json!({
            "page": page_number,
            "drawing": id,
            "subject": spec["ref"],
            "number": spec["number"].as_str().unwrap_or(id),
            "revision": spec["revision"].as_str().unwrap_or("-"),
            "size_mm": page.size,
        }));
        Ok(page)
    });
    {
        let mut output = BufWriter::new(temporary.as_file_mut());
        pdf::document(&mut output, count, pages)?;
        output.flush()?;
    }
    temporary.as_file().sync_all()?;
    temporary
        .persist(path)
        .with_context(|| format!("Writing {}", path.display()))?;
    Ok(json!({"output": path, "page_count": count, "pages": records}))
}
