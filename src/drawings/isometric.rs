use super::{Result, Sheet, View, scale_label};
use crate::kernel::Shape;
use serde::Deserialize;
use serde_json::Value;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Spec {
    corner: Option<String>,
    height_mm: Option<f64>,
    scale: Option<f64>,
}

/// Draw the assembled or exploded shape independently of any section in the principal views.
pub(super) fn add(sheet: &mut Sheet, shape: &Shape, spec: &Value, zone: [f64; 4]) -> Result<f64> {
    let options = match spec.get("isometric") {
        None | Some(Value::Bool(false)) => return Ok(0.),
        Some(Value::Bool(true)) => Spec::default(),
        Some(value) => serde_json::from_value(value.clone())
            .map_err(|e| format!("Invalid drawing.isometric: {e}"))?,
    };
    let corner = match options.corner.as_deref().unwrap_or("front-right") {
        "front-right" => "iso-front-right",
        "front-left" => "iso-front-left",
        "rear-right" => "iso-rear-right",
        "rear-left" => "iso-rear-left",
        _ => {
            return Err(
                "isometric.corner must be front-right, front-left, rear-right or rear-left".into(),
            );
        }
    };
    let [left, top, right, bottom] = zone;
    let height = options.height_mm.unwrap_or((bottom - top).min(60.));
    if height <= 10. || height > bottom - top {
        return Err(format!(
            "isometric.height_mm must exceed 10 mm and fit the available {} mm",
            super::num(bottom - top)
        ));
    }
    let curves = shape.project(corner)?;
    let mut low = [f64::INFINITY; 2];
    let mut high = [f64::NEG_INFINITY; 2];
    for point in curves
        .iter()
        .filter(|(hidden, _)| !hidden)
        .flat_map(|(_, points)| points)
    {
        for axis in 0..2 {
            low[axis] = low[axis].min(point[axis]);
            high[axis] = high[axis].max(point[axis]);
        }
    }
    if (0..2).any(|i| !low[i].is_finite() || high[i] <= low[i]) {
        return Err("Isometric projection has no visible extent".into());
    }
    let limit = ((right - left - 6.) / (high[0] - low[0])).min((height - 10.) / (high[1] - low[1]));
    let scale = options.scale.unwrap_or(limit);
    if !(scale > 0. && scale <= limit) {
        return Err(format!(
            "isometric.scale must be positive and fit the inset (maximum {})",
            super::num(limit)
        ));
    }
    let view = View {
        name: "isometric",
        projection: corner,
        curves,
        model_center: [(low[0] + high[0]) / 2., (low[1] + high[1]) / 2.],
        paper_center: [(left + right) / 2., top + (height - 4.) / 2.],
        zone: [left, top, right, top + height],
        scale,
    };
    view.geometry(sheet, false)?;
    let label = options.scale.map_or_else(
        || "ISOMETRIC".to_owned(),
        |s| format!("ISOMETRIC    {}", scale_label(s)),
    );
    sheet.centred([view.paper_center[0], top + height - 1.], 2.8, &label);
    Ok(height)
}
