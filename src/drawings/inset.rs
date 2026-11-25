use super::{Curve, Mark, Point, Result, Sheet, View, field, point};
use serde_json::Value;

// Liang-Barsky clipping keeps only the part of a projected edge inside the crop.
pub(super) fn clip(a: Point, b: Point, rect: [f64; 4]) -> Option<[Point; 2]> {
    let mut t0: f64 = 0.;
    let mut t1: f64 = 1.;
    for axis in 0..2 {
        let d = b[axis] - a[axis];
        if d.abs() < 1e-14 {
            if a[axis] < rect[axis] || a[axis] > rect[axis + 2] {
                return None;
            }
            continue;
        }
        let u0 = (rect[axis] - a[axis]) / d;
        let u1 = (rect[axis + 2] - a[axis]) / d;
        t0 = t0.max(u0.min(u1));
        t1 = t1.min(u0.max(u1));
    }
    if t1 - t0 < 1e-12 {
        return None;
    }
    let at = |t: f64| [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
    Some([at(t0), at(t1)])
}

fn cropped(curves: &[Curve], bounds: [f64; 4]) -> Vec<Curve> {
    let mut result = vec![];
    for (hidden, source) in curves {
        let mut run = Vec::new();
        for segment in source.windows(2) {
            let Some([start, end]) = clip(segment[0], segment[1], bounds) else {
                continue;
            };
            if run.last() != Some(&start) {
                if run.len() > 1 {
                    result.push((*hidden, std::mem::take(&mut run)));
                }
                run.push(start);
            }
            run.push(end);
        }
        if run.len() > 1 {
            result.push((*hidden, run));
        }
    }
    result
}

pub(super) fn add(
    sheet: &mut Sheet,
    views: &mut Vec<View>,
    spec: &Value,
    zone: [f64; 4],
    hidden: bool,
    section_view: Option<&str>,
) -> Result<f64> {
    let Some(detail) = spec.get("detail") else {
        return Ok(0.);
    };
    let source = field(detail, "source", "top")?;
    let parent = views
        .iter()
        .find(|v| v.name == source)
        .ok_or("Unknown detail source view")?;
    if section_view == Some(source) {
        return Err("Choose an unsectioned view as the detail source".into());
    }
    let center = point(detail, "center")?;
    let [w, h] = point(detail, "size")?;
    let scale = detail["scale"]
        .as_f64()
        .filter(|v| *v > parent.scale)
        .ok_or("Detail scale must exceed the source view scale")?;
    if w <= 0. || h <= 0. {
        return Err("Detail width and height must be positive".into());
    }
    let bounds = [
        center[0] - w / 2.,
        center[1] - h / 2.,
        center[0] + w / 2.,
        center[1] + h / 2.,
    ];
    let [left, top, right, bottom] = zone;
    let height = h * scale + 22.;
    if w * scale + 26. > right - left || height > bottom - top {
        return Err("Enlarged detail exceeds available view area".into());
    }
    let view = View {
        name: "detail",
        projection: parent.projection,
        curves: cropped(&parent.curves, bounds),
        model_center: center,
        paper_center: [(left + right) / 2., top + height / 2. - 2.],
        zone: [left, top, right, top + height],
        scale,
    };
    let [x0, y0] = parent.point([bounds[0], bounds[3]]);
    let [x1, y1] = parent.point([bounds[2], bounds[1]]);
    if x0 < parent.zone[0] + 2.
        || y0 < parent.zone[1] + 5.
        || x1 > parent.zone[2] - 2.
        || y1 > parent.zone[3] - 3.
    {
        return Err("Detail locator falls outside its source view".into());
    }
    sheet.marks.push(Mark::Line(
        vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]],
        0.18,
        true,
    ));
    sheet.text([x0, y0 - 1.5], 3., "B");
    view.geometry(sheet, hidden)?;
    let label = format!("DETAIL B    {}", super::scale_label(scale));
    sheet.centred([view.paper_center[0], top + height - 2.], 2.8, &label);
    views.push(view);
    Ok(height)
}
