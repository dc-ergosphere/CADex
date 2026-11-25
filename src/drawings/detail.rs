use super::{Mark, Point, Result, Sheet, View, approx_width, field, point};
use crate::kernel::Shape;
use cadrum::SurfaceKind;
use serde_json::Value;
use std::collections::BTreeSet;

fn rect(sheet: &mut Sheet, x: f64, y: f64, w: f64, h: f64) {
    sheet.marks.push(Mark::Line(
        vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h], [x, y]],
        0.25,
        false,
    ));
}

fn circle(sheet: &mut Sheet, c: Point, r: f64) {
    let path = (0..=48)
        .map(|i| {
            let a = std::f64::consts::TAU * i as f64 / 48.;
            [c[0] + r * a.cos(), c[1] + r * a.sin()]
        })
        .collect();
    sheet.marks.push(Mark::Line(path, 0.25, false));
}

fn check_box(view: &View, start: Point, w: f64, h: f64) -> Result<()> {
    let [l, t, r, b] = view.zone;
    if start[0] < l + 0.5 || start[1] < t + 0.5 || start[0] + w > r - 0.5 || start[1] + h > b - 0.5
    {
        return Err(format!("Annotation falls outside the {} view", view.name));
    }
    Ok(())
}

fn anchor(view: &View, spec: &Value) -> Result<(Point, Point)> {
    let p = view.point(view.snap(point(spec, "anchor")?)?);
    let offset = point(spec, "offset_mm")?;
    Ok((p, [p[0] + offset[0], p[1] + offset[1]]))
}

fn datum(
    sheet: &mut Sheet,
    view: &View,
    spec: &Value,
    defined: &mut BTreeSet<String>,
) -> Result<()> {
    let name = field(spec, "label", "")?;
    if name.is_empty()
        || name.len() > 3
        || !name.bytes().all(|b| b.is_ascii_uppercase())
        || !defined.insert(name.into())
    {
        return Err("Datum labels must be unique uppercase letters (1 to 3 characters)".into());
    }
    let (p, end) = anchor(view, spec)?;
    let (dx, dy) = (end[0] - p[0], end[1] - p[1]);
    let len = dx.hypot(dy);
    if len < 5. {
        return Err("Datum flag offset must be at least 5 mm".into());
    }
    let (u, v) = (dx / len, dy / len);
    let tip = [p[0] + 2.6 * u, p[1] + 2.6 * v];
    sheet.marks.push(Mark::Triangle([
        [p[0] - v * 1.4, p[1] + u * 1.4],
        [p[0] + v * 1.4, p[1] - u * 1.4],
        tip,
    ]));
    sheet.line(tip, end, 0.25);
    let w = approx_width(name, 3.5) + 3.;
    let (x, y) = if dy.abs() > dx.abs() {
        (end[0] - w / 2., if dy > 0. { end[1] } else { end[1] - 6. })
    } else {
        (if dx >= 0. { end[0] } else { end[0] - w }, end[1] - 3.)
    };
    check_box(view, [x, y], w, 6.)?;
    rect(sheet, x, y, w, 6.);
    sheet.centred([x + w / 2., y + 4.25], 3.5, name);
    Ok(())
}

fn characteristic(sheet: &mut Sheet, p: Point, kind: &str) -> Result<()> {
    let [x, y] = p;
    let path = match kind {
        "straightness" => vec![[x - 2., y], [x + 2., y]],
        "flatness" => vec![
            [x - 2., y + 1.],
            [x + 1., y + 1.],
            [x + 2., y - 1.],
            [x - 1., y - 1.],
            [x - 2., y + 1.],
        ],
        "roundness" => {
            circle(sheet, p, 1.7);
            return Ok(());
        }
        "parallelism" => {
            sheet.line([x - 2., y + 1.6], [x, y - 1.6], 0.25);
            vec![[x, y + 1.6], [x + 2., y - 1.6]]
        }
        "perpendicularity" => {
            sheet.line([x, y - 1.75], [x, y + 1.4], 0.25);
            vec![[x - 2., y + 1.4], [x + 2., y + 1.4]]
        }
        "position" => {
            circle(sheet, p, 1.4);
            sheet.line([x, y - 2.1], [x, y + 2.1], 0.25);
            vec![[x - 2.1, y], [x + 2.1, y]]
        }
        _ => {
            return Err(format!(
                "Unsupported geometric tolerance characteristic {kind}"
            ));
        }
    };
    sheet.marks.push(Mark::Line(path, 0.25, false));
    Ok(())
}

fn control_frame(
    sheet: &mut Sheet,
    view: &View,
    spec: &Value,
    defined: &BTreeSet<String>,
) -> Result<()> {
    let kind = field(spec, "characteristic", "")?;
    let zone = spec["zone_mm"]
        .as_f64()
        .filter(|&f| f > 0.)
        .ok_or("Feature control frame requires positive zone_mm")?;
    let (p, end) = anchor(view, spec)?;
    let diameter = super::boolean(spec, "diametrical", false)?;
    let value = format!("{}{}", if diameter { "Ø" } else { "" }, zone);
    let mut refs = vec![];
    if let Some(r) = spec.get("datums") {
        for d in r
            .as_array()
            .ok_or("Feature control frame datums must be a list")?
        {
            let name = d
                .as_str()
                .filter(|n| defined.contains(*n))
                .ok_or("Feature control frame refers to an undefined sheet datum")?;
            if refs.contains(&name) || refs.len() >= 3 {
                return Err(
                    "Feature control frame needs at most three distinct datum references".into(),
                );
            }
            refs.push(name);
        }
    }
    if matches!(kind, "flatness" | "roundness" | "straightness") && !refs.is_empty() {
        return Err("Form controls do not take datum references".into());
    }
    if matches!(kind, "perpendicularity" | "parallelism") && refs.is_empty() {
        return Err("Orientation controls require a datum".into());
    }
    let cells: Vec<_> = std::iter::once(value.as_str())
        .chain(refs)
        .map(|label| (label, approx_width(label, 3.2) + 2.4))
        .collect();
    let width = 6. + cells.iter().map(|(_, w)| w).sum::<f64>();
    let x = if end[0] >= p[0] {
        end[0]
    } else {
        end[0] - width
    };
    check_box(view, [x, end[1] - 3.], width, 6.)?;
    sheet.leader(p, end)?;
    rect(sheet, x, end[1] - 3., width, 6.);
    characteristic(sheet, [x + 3., end[1]], kind)?;
    let mut cursor = x + 6.;
    for (text, w) in cells {
        sheet.line([cursor, end[1] - 3.], [cursor, end[1] + 3.], 0.25);
        sheet.centred([cursor + w / 2., end[1] + 1.2], 3.2, text);
        cursor += w;
    }
    Ok(())
}

fn radius(
    sheet: &mut Sheet,
    view: &View,
    spec: &Value,
    shape: &Shape,
    decimals: usize,
) -> Result<()> {
    let start = sheet.marks.len();
    let c = point(spec, "center")?;
    let raw = view.snap(point(spec, "anchor")?)?;
    let r = (raw[0] - c[0]).hypot(raw[1] - c[1]);
    let (u, v, axis) = match view.projection {
        "top" => (0, 1, 2),
        "front" => (0, 2, 1),
        _ => (1, 2, 0),
    };
    let mut radii = Vec::new();
    for face in shape.0.iter().flat_map(|s| s.iter_face()) {
        let Some(s) = face.surface() else { continue };
        if let SurfaceKind::Cylinder { radius } = s.kind
            && s.axis_z[axis].abs() > 1. - 1e-10
            && (s.origin[u] - c[0]).hypot(s.origin[v] - c[1]) < 1e-5
            && (r - radius).abs() < 0.03
            && !radii.iter().any(|v: &f64| (v - radius).abs() < 1e-7)
        {
            radii.push(radius);
        }
    }
    let [r] = radii.as_slice() else {
        return Err("Radial dimension must resolve one analytical cylindrical radius at this anchor and center".into());
    };
    let (kind, value, mut label) = match field(spec, "kind", "radius")? {
        "radius" => ("radius", *r, format!("R{r:.decimals$}")),
        "diameter" => ("diameter", 2. * r, format!("Ø{:.decimals$}", 2. * r)),
        _ => return Err("Radial dimension kind must be radius or diameter".into()),
    };
    for key in ["fit", "tolerance"] {
        if let Some(v) = spec.get(key) {
            label.push(' ');
            label.push_str(v.as_str().ok_or("Radial fit and tolerance must be text")?);
        }
    }
    sheet.inspection_dimension(spec, &mut label, kind, value, decimals, view.name)?;
    let (p, end) = anchor(view, spec)?;
    check_box(
        view,
        [end[0] + 1., end[1] - 3.],
        approx_width(&label, 3.),
        3.5,
    )?;
    sheet.leader(p, end)?;
    sheet.text([end[0] + 1., end[1]], 3., label);
    sheet.record_dimension(view, start, kind, value, &[view.point(c), p]);
    Ok(())
}

fn angle(sheet: &mut Sheet, view: &View, spec: &Value, decimals: usize) -> Result<()> {
    let mark_start = sheet.marks.len();
    let center = view.point(view.snap(point(spec, "vertex")?)?);
    let a = view.point(view.snap(point(spec, "a")?)?);
    let b = view.point(view.snap(point(spec, "b")?)?);
    let dir = |p: Point| (p[1] - center[1]).atan2(p[0] - center[0]);
    if [a, b]
        .iter()
        .any(|p| (p[1] - center[1]).hypot(p[0] - center[0]) < 1e-6)
    {
        return Err("Angular dimension needs two nonzero rays".into());
    }
    let start = dir(a);
    let delta = (dir(b) - start).sin().atan2((dir(b) - start).cos());
    if delta.abs() < 1e-6 || (delta.abs() - std::f64::consts::PI).abs() < 1e-6 {
        return Err("Angular dimension needs two non-collinear rays".into());
    }
    let r = spec["radius_mm"]
        .as_f64()
        .filter(|r| *r >= 4.)
        .ok_or("Angular dimension radius_mm must be at least 4 mm on paper")?;
    let polar = |t: f64, rr: f64| [center[0] + rr * t.cos(), center[1] + rr * t.sin()];
    let count = (delta.abs() * 24.).ceil() as usize;
    let path: Vec<_> = (0..=count)
        .map(|i| polar(start + delta * i as f64 / count as f64, r))
        .collect();
    for p in &path {
        check_box(view, *p, 0., 0.)?;
    }
    sheet.marks.push(Mark::Line(path, 0.18, false));
    for (t, p, sign) in [
        (start, a, delta.signum()),
        (start + delta, b, -delta.signum()),
    ] {
        let arm = (p[0] - center[0]).hypot(p[1] - center[1]);
        if arm < r + 1. {
            sheet.line(p, polar(t, r + 1.5), 0.18);
        }
        let tip = polar(t, r);
        let (dx, dy) = (-sign * t.sin(), sign * t.cos());
        sheet.marks.push(Mark::Triangle([
            tip,
            [tip[0] + 2.1 * dx - 0.42 * dy, tip[1] + 2.1 * dy + 0.42 * dx],
            [tip[0] + 2.1 * dx + 0.42 * dy, tip[1] + 2.1 * dy - 0.42 * dx],
        ]));
    }
    let mut label = format!("{:.decimals$}°", delta.abs().to_degrees());
    if let Some(t) = spec.get("tolerance") {
        label.push(' ');
        label.push_str(t.as_str().ok_or("Angular tolerance must be text")?);
    }
    sheet.inspection_dimension(
        spec,
        &mut label,
        "angular",
        delta.abs().to_degrees(),
        decimals,
        view.name,
    )?;
    let width = approx_width(&label, 3.);
    let middle = start + delta / 2.;
    // A tagged tolerance often spans several times the old three-millimetre
    // arc offset. Keep the entire label beyond the arc's tangent at its midpoint.
    let clearance = if spec.get("inspection").is_some() {
        (0.5 * width * middle.cos().abs() + 3. * middle.sin().max(0.) + 1.5).max(3.)
    } else {
        3.
    };
    let text = polar(middle, r + clearance);
    check_box(view, [text[0] - width / 2., text[1] - 3.], width, 3.5)?;
    sheet.centred(text, 3., &label);
    sheet.record_dimension(
        view,
        mark_start,
        "angular",
        delta.abs().to_degrees(),
        &[center, a, b],
    );
    Ok(())
}

pub(super) fn annotations(
    sheet: &mut Sheet,
    spec: &Value,
    views: &[View],
    shape: &Shape,
    decimals: usize,
) -> Result<()> {
    let mut defined = BTreeSet::new();
    for key in [
        "datum_flags",
        "feature_controls",
        "radial_dimensions",
        "angular_dimensions",
    ] {
        let Some(entries) = spec.get(key) else {
            continue;
        };
        for item in entries
            .as_array()
            .ok_or_else(|| format!("{key} must be an array"))?
        {
            let view = field(item, "view", "top")?;
            let view = views
                .iter()
                .find(|v| v.name == view)
                .ok_or_else(|| format!("Unknown annotation view {view}"))?;
            match key {
                "datum_flags" => datum(sheet, view, item, &mut defined)?,
                "feature_controls" => control_frame(sheet, view, item, &defined)?,
                "radial_dimensions" => radius(sheet, view, item, shape, decimals)?,
                _ => angle(sheet, view, item, decimals)?,
            }
        }
    }
    Ok(())
}
