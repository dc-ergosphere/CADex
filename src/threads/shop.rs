use super::*;
use crate::project::Project;
use csv::StringRecord;

/// Bind shop leaders to a verified definition-space thread cylinder.
pub(crate) fn resolve_leaders(model: &Model, spec: &mut Value) -> Result<()> {
    let root = spec["ref"]
        .as_str()
        .context("Missing drawing subject")?
        .to_owned();
    let Some(items) = spec.get_mut("callouts").and_then(Value::as_array_mut) else {
        return Ok(());
    };
    for item in items {
        let Some(id) = item.get("thread_ref") else {
            continue;
        };
        let id = id.as_str().context("thread_ref requires a thread ID")?;
        ensure!(
            item.as_object()
                .unwrap()
                .keys()
                .all(|k| matches!(k.as_str(), "thread_ref" | "view" | "offset_mm")),
            "A thread_ref leader sets its anchor and text from the thread declaration"
        );
        ensure!(
            model.leaves(&root).is_err(),
            "Use thread_ref on a part shop drawing"
        );
        let t = model
            .part_threads(&root)
            .iter()
            .find(|t| t.id == id)
            .with_context(|| format!("Unknown thread {id} in {root}"))?;
        let p = t.surface_point_mm;
        let anchor = match item["view"].as_str() {
            Some("top") => [p[0], p[1]],
            Some("front") => [p[0], p[2]],
            Some("right") => [p[1], p[2]],
            _ => anyhow::bail!("Expected a top, front or right thread view"),
        };
        let label = format!(
            "{} / {} FULL FROM {}",
            t.designation, t.full_thread_length_mm, t.full_thread_start_mm
        );
        let obj = item.as_object_mut().unwrap();
        obj.remove("thread_ref");
        obj.insert("anchor".into(), json!(anchor));
        obj.insert("text".into(), json!(label));
    }
    Ok(())
}

/// Compare thread data in a signed-coordinate table to its source declaration
/// without regenerating the CAD model during package inspection.
pub(crate) fn audit_row(p: &Project, root: &str, path: &str, row: &StringRecord) -> Result<()> {
    let mut name = root;
    if p.assemblies.iter().any(|v| v["id"] == root) {
        for segment in path.split('/') {
            name = p
                .assemblies
                .iter()
                .find(|a| a["id"] == name)
                .and_then(|a| a["instances"].as_array())
                .and_then(|xs| xs.iter().find(|x| x["id"] == segment))
                .and_then(|x| x["ref"].as_str())
                .context("Unknown thread occurrence")?;
        }
    } else {
        ensure!(root == path, "Unexpected part occurrence");
    }
    let part = p
        .parts
        .iter()
        .find(|v| v["id"] == name)
        .context("Thread chart requires a part")?;
    let source = project::evaluated_spec(p, part)?;
    let item = source["threads"]
        .as_array()
        .and_then(|xs| xs.iter().find(|x| x["id"].as_str() == Some(&row[37])))
        .context("Unknown source thread in setup")?;
    let d: Declaration = serde_json::from_value(item.clone())?;
    let n = |v: &Value| parts::geometric_value(v, &source["parameters"]);
    let major = n(&d.nominal_diameter)?;
    let pitch = n(&d.pitch)?;
    let label = format!(
        "M{major} x {pitch} - {}{}",
        d.class,
        if d.hand == Hand::Left { " LH" } else { "" }
    );
    ensure!(
        d.kind == Kind::Internal
            && row[38] == label
            && &row[41] == d.hand.as_str()
            && row[42] == d.class,
        "Thread designation differs from source"
    );
    for (col, v) in [
        (39, major),
        (40, pitch),
        (43, n(&d.full_thread_start)?),
        (44, n(&d.full_thread_length)?),
        (45, n(&d.modeled_diameter)?),
    ] {
        ensure!(
            (row[col].parse::<f64>()? - v).abs() < 1e-7,
            "Thread dimensions differ from source"
        );
    }
    Ok(())
}
