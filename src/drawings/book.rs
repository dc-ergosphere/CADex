//! Ordered factory books compiled directly from the same resolved vector sheets.
use super::{hole_setup::Chart, pdf, project_layout};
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
    write_book_with_setups(p, model, requested, false, path)
}

pub fn write_book_with_setups(
    p: &Project,
    model: &Model,
    requested: &[String],
    include_setups: bool,
    path: &Path,
) -> Result<Value> {
    ensure!(
        path.extension()
            .and_then(|s| s.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf")),
        "Drawing book output must have a .pdf extension"
    );
    let selected = selected(p, requested)?;
    let mut setups = Vec::new();
    if include_setups {
        for spec in &p.hole_setups {
            let map = crate::hole_map::measure(model, spec)
                .with_context(|| format!("Drawing book setup {}", spec["id"]))?;
            let chart = Chart::new(&map);
            setups.push((map, chart));
        }
    }
    let count = selected.len() + setups.iter().map(|(_, c)| c.count()).sum::<usize>();
    ensure!(count > 0, "Project has no drawings or selected setup pages");
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let mut temporary = tempfile::NamedTempFile::new_in(dir)?;
    let mut records = Vec::with_capacity(count);
    let drawing_pages = selected
        .into_iter()
        .enumerate()
        .map(|(index, drawing)| -> Result<_> {
            let id = project::id(drawing)?;
            let page_number = index + 1;
            let (layout, spec) = project_layout(p, model, drawing)
                .with_context(|| format!("Drawing book page {page_number} ({id})"))?;
            let page = pdf::page(&layout)
                .map_err(anyhow::Error::msg)
                .with_context(|| format!("Drawing book page {page_number} ({id})"))?;
            let record = json!({
                "drawing": id,
                "subject": spec["ref"],
                "number": spec["number"].as_str().unwrap_or(id),
                "revision": spec["revision"].as_str().unwrap_or("-"),
                "size_mm": page.size,
            });
            Ok((page, record))
        });
    let setup_pages=setups.iter().flat_map(|(map,chart)| (0..chart.count()).map(move|index| -> Result<_> {
        let page=chart.page(map,index).with_context(||format!("Setup {} page {}",map.id,index+1))?;
        let record=json!({"kind":"hole_setup","setup":map.id,"number":map.number,"subject":map.subject,"occurrence":map.occurrence,"setup_page":index+1,"setup_page_count":chart.count(),"size_mm":page.size});
        Ok((page,record))
    }));
    let pages = drawing_pages
        .chain(setup_pages)
        .enumerate()
        .map(|(i, item)| {
            let (page, mut record) = item?;
            record["page"] = json!(i + 1);
            records.push(record);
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
