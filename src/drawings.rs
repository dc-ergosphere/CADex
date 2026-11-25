//! Scaled third-angle engineering drawings. All sheet coordinates are in millimetres.
mod detail;
mod dxf_sheet;
mod inset;
mod isometric;
mod model_dimensions;
mod section;
use crate::kernel::Shape;
use model_dimensions::DimensionCapture;
use section::Section;
use serde_json::Value;
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::Path;

type Point = [f64; 2];
type Curve = (bool, Vec<Point>);
type Result<T> = std::result::Result<T, String>;

#[derive(Clone)]
enum Mark {
    Line(Vec<Point>, f64, bool),
    Triangle([Point; 3]),
    Text(Point, f64, String),
}

struct Sheet {
    size: Point,
    marks: Vec<Mark>,
    dimension_capture: Option<DimensionCapture>,
}

fn num(x: f64) -> String {
    let s = format!("{:.5}", if x.abs() < 0.000005 { 0.0 } else { x });
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn field<'a>(spec: &'a Value, key: &str, default: &'a str) -> Result<&'a str> {
    spec.get(key).map_or(Ok(default), |value| {
        value
            .as_str()
            .ok_or_else(|| format!("drawing.{key} must be text"))
    })
}

fn boolean(spec: &Value, key: &str, default: bool) -> Result<bool> {
    spec.get(key).map_or(Ok(default), |v| {
        v.as_bool()
            .ok_or_else(|| format!("drawing.{key} must be true or false"))
    })
}

fn approx_width(text: &str, size: f64) -> f64 {
    // Helvetica advance widths in em, rounded up so long fields fail visibly.
    text.chars()
        .map(|c| match c {
            'i' | 'l' | '.' | ',' | ':' | '!' | '|' | ' ' => 0.29,
            'f' | 'j' | 'r' | 't' | '(' | ')' | '-' => 0.36,
            'm' | 'w' | 'M' | 'W' | '@' | '%' => 1.0,
            'A'..='Z' | 'Ø' => 0.8,
            _ => 0.62,
        })
        .sum::<f64>()
        * size
}

impl Sheet {
    fn line(&mut self, a: Point, b: Point, weight: f64) {
        self.marks.push(Mark::Line(vec![a, b], weight, false));
    }
    fn text(&mut self, p: Point, size: f64, text: impl Into<String>) {
        self.marks.push(Mark::Text(p, size, text.into()));
    }
    fn field(&mut self, p: Point, size: f64, text: &str, width: f64) -> Result<()> {
        if text.chars().any(char::is_control) || approx_width(text, size) > width {
            return Err(format!(
                "Drawing text exceeds field width or contains a control character: {text}"
            ));
        }
        self.text(p, size, text);
        Ok(())
    }
    fn centred(&mut self, p: Point, size: f64, text: &str) {
        self.text([p[0] - approx_width(text, size) / 2., p[1]], size, text);
    }
    fn arrow(&mut self, tip: Point, axis: usize, direction: f64) {
        let mut a = tip;
        a[axis] += direction * 2.1;
        a[1 - axis] += 0.42;
        let mut b = a;
        b[1 - axis] -= 0.84;
        self.marks.push(Mark::Triangle([tip, a, b]));
    }
    fn leader(&mut self, target: Point, end: Point) -> Result<()> {
        let delta = [end[0] - target[0], end[1] - target[1]];
        let len = delta[0].hypot(delta[1]);
        if len < 4. {
            return Err("Leader line must be at least 4 mm long".into());
        }
        self.line(target, end, 0.18);
        let (dx, dy) = (delta[0] / len, delta[1] / len);
        self.marks.push(Mark::Triangle([
            target,
            [
                target[0] + 2.2 * dx - 0.45 * dy,
                target[1] + 2.2 * dy + 0.45 * dx,
            ],
            [
                target[0] + 2.2 * dx + 0.45 * dy,
                target[1] + 2.2 * dy - 0.45 * dx,
            ],
        ]));
        Ok(())
    }
    fn dimension(
        &mut self,
        a: Point,
        b: Point,
        axis: usize,
        line_at: f64,
        label: &str,
        view_right: f64,
    ) {
        let cross = 1 - axis;
        let mut tips = [a, b];
        for tip in &mut tips {
            let sign = (line_at - tip[cross]).signum();
            let mut start = *tip;
            start[cross] += sign;
            let mut end = *tip;
            end[cross] = line_at + 1.2 * sign;
            self.line(start, end, 0.18);
            tip[cross] = line_at;
        }
        if tips[0][axis] > tips[1][axis] {
            tips.swap(0, 1);
        }
        let outside = tips[1][axis] - tips[0][axis] < 6.;
        let dir = if outside { -1. } else { 1. };
        for (tip, sign) in [(tips[0], dir), (tips[1], -dir)] {
            self.arrow(tip, axis, sign);
        }
        if outside {
            tips[0][axis] -= 4.;
            tips[1][axis] += 4.;
        }
        self.line(tips[0], tips[1], 0.18);
        if axis == 0 {
            self.centred([(a[0] + b[0]) / 2., line_at - 1.1], 3., label);
        } else {
            let width = approx_width(label, 3.);
            let x = if line_at >= a[0].max(b[0]) && line_at + 1. + width <= view_right - 2. {
                line_at + 1.
            } else {
                line_at - 1. - width
            };
            self.text([x, (a[1] + b[1]) / 2. + 1.], 3., label);
        }
    }
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn svg(sheet: &Sheet) -> Vec<u8> {
    let [w, h] = sheet.size;
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}mm\" height=\"{h}mm\" viewBox=\"0 0 {w} {h}\">\n"
    );
    for mark in &sheet.marks {
        match mark {
            Mark::Line(points, weight, hidden) => {
                let points = points
                    .iter()
                    .map(|[x, y]| format!("{},{}", num(*x), num(*y)))
                    .collect::<Vec<_>>()
                    .join(" ");
                let dash = if *hidden {
                    " stroke-dasharray=\"2 1\""
                } else {
                    ""
                };
                writeln!(out, "<polyline points=\"{points}\" fill=\"none\" stroke=\"black\" stroke-width=\"{weight}\"{dash}/>").unwrap();
            }
            Mark::Triangle(points) => {
                let points = points
                    .iter()
                    .map(|[x, y]| format!("{},{}", num(*x), num(*y)))
                    .collect::<Vec<_>>()
                    .join(" ");
                writeln!(out, "<polygon points=\"{points}\"/>").unwrap();
            }
            Mark::Text([x, y], size, text) => {
                writeln!(out,"<text x=\"{}\" y=\"{}\" font-family=\"Arial, sans-serif\" font-size=\"{size}\">{}</text>",num(*x),num(*y),xml(text)).unwrap();
            }
        }
    }
    out.push_str("</svg>\n");
    out.into_bytes()
}

fn pdf_literal(text: &str) -> Result<String> {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '(' | ')' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            ' '..='~' => out.push(c),
            '\u{00a0}'..='\u{00ff}' => write!(out, "\\{:03o}", c as u32).unwrap(),
            '–' => out.push_str("\\226"),
            '—' => out.push_str("\\227"),
            '’' => out.push_str("\\222"),
            '⌀' => out.push_str("\\330"),
            _ => {
                return Err(format!(
                    "PDF font cannot represent '{c}'. Use SVG for this character."
                ));
            }
        }
    }
    Ok(out)
}

fn pdf(sheet: &Sheet) -> Result<Vec<u8>> {
    let unit = 72. / 25.4;
    let [w, h] = sheet.size;
    let mut stream = format!("q {} 0 0 {} 0 0 cm\n", num(unit), num(unit));
    for mark in &sheet.marks {
        match mark {
            Mark::Text([x, y], size, text) => writeln!(
                stream,
                "BT /F1 {size} Tf {} {} Td ({}) Tj ET",
                num(*x),
                num(h - y),
                pdf_literal(text)?
            )
            .unwrap(),
            Mark::Triangle(points) => {
                for (i, [x, y]) in points.iter().enumerate() {
                    writeln!(
                        stream,
                        "{} {} {}",
                        num(*x),
                        num(h - y),
                        if i == 0 { "m" } else { "l" }
                    )
                    .unwrap();
                }
                stream.push_str("h f\n");
            }
            Mark::Line(points, width, dash) => {
                writeln!(
                    stream,
                    "{width} w {} 0 d",
                    if *dash { "[2 1]" } else { "[]" }
                )
                .unwrap();
                for (i, [x, y]) in points.iter().enumerate() {
                    writeln!(
                        stream,
                        "{} {} {}",
                        num(*x),
                        num(h - y),
                        if i == 0 { "m" } else { "l" }
                    )
                    .unwrap();
                }
                stream.push_str("S\n");
            }
        }
    }
    stream.push_str("Q\n");
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>",
            num(w * unit),
            num(h * unit)
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_owned(),
        format!("<< /Length {} >>\nstream\n{stream}endstream", stream.len()),
    ];
    let mut out = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (i, obj) in objects.iter().enumerate() {
        offsets.push(out.len());
        writeln!(out, "{} 0 obj\n{obj}\nendobj", i + 1).unwrap();
    }
    let start = out.len();
    out.push_str("xref\n0 6\n0000000000 65535 f \n");
    for offset in offsets {
        writeln!(out, "{offset:010} 00000 n ").unwrap();
    }
    writeln!(
        out,
        "trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{start}\n%%EOF"
    )
    .unwrap();
    Ok(out.into_bytes())
}

struct View {
    name: &'static str,
    projection: &'static str,
    curves: Vec<Curve>,
    model_center: Point,
    paper_center: Point,
    zone: [f64; 4],
    scale: f64,
}

impl View {
    fn point(&self, world: Point) -> Point {
        [
            self.paper_center[0] + (world[0] - self.model_center[0]) * self.scale,
            self.paper_center[1] - (world[1] - self.model_center[1]) * self.scale,
        ]
    }
    fn model_point(&self, paper: Point) -> Point {
        [
            self.model_center[0] + (paper[0] - self.paper_center[0]) / self.scale,
            self.model_center[1] - (paper[1] - self.paper_center[1]) / self.scale,
        ]
    }
    fn snap(&self, target: Point) -> Result<Point> {
        let mut nearest = None;
        let mut error = f64::INFINITY;
        for (_, points) in &self.curves {
            for seg in points.windows(2) {
                let (a, b) = (seg[0], seg[1]);
                let d = [b[0] - a[0], b[1] - a[1]];
                let len2 = d[0] * d[0] + d[1] * d[1];
                if len2 == 0. {
                    continue;
                }
                let t =
                    (((target[0] - a[0]) * d[0] + (target[1] - a[1]) * d[1]) / len2).clamp(0., 1.);
                let p = [a[0] + t * d[0], a[1] + t * d[1]];
                let err = (target[0] - p[0]).hypot(target[1] - p[1]);
                if err < error {
                    nearest = Some(p);
                    error = err;
                }
            }
        }
        let nearest =
            nearest.ok_or_else(|| format!("{} view has no selectable geometry", self.name))?;
        if error > 0.025 {
            return Err(format!(
                "{} view anchor {:?} misses projected geometry by {} mm (nearest [{}, {}] mm, snap tolerance 0.025 mm)",
                self.name,
                target,
                num(error),
                num(nearest[0]),
                num(nearest[1])
            ));
        }
        Ok(nearest)
    }
    fn geometry(&self, sheet: &mut Sheet, hidden_lines: bool) -> Result<()> {
        for hidden in [true, false] {
            if hidden && !hidden_lines {
                continue;
            }
            for (_, points) in self.curves.iter().filter(|(h, _)| *h == hidden) {
                if points.len() < 2 {
                    continue;
                }
                let line: Vec<_> = points.iter().map(|p| self.point(*p)).collect();
                if line.iter().flatten().any(|v| !v.is_finite()) {
                    return Err(format!("Non-finite {} view projection", self.name));
                }
                sheet
                    .marks
                    .push(Mark::Line(line, if hidden { 0.18 } else { 0.35 }, hidden));
            }
        }
        if !self.curves.iter().any(|(h, p)| !h && p.len() > 1) {
            return Err(format!("{} view has no visible edges", self.name));
        }
        Ok(())
    }
}

fn point(spec: &Value, key: &str) -> Result<Point> {
    serde_json::from_value(spec[key].clone()).map_err(|_| format!("drawing.{key} requires [x, y]"))
}

fn custom_annotations(
    sheet: &mut Sheet,
    spec: &Value,
    views: &[View],
    decimals: usize,
    bores: &[Bore],
    bounds: [f64; 6],
) -> Result<()> {
    for name in ["dimensions", "callouts"] {
        let Some(value) = spec.get(name) else {
            continue;
        };
        let items = value
            .as_array()
            .ok_or_else(|| format!("drawing.{name} must be an array"))?;
        for (index, item) in items.iter().enumerate() {
            let start = sheet.marks.len();
            let view_name = field(item, "view", "top")?;
            let view = views
                .iter()
                .find(|v| v.name == view_name)
                .ok_or_else(|| format!("Unknown view {view_name}"))?;
            let [left, top, right, bottom] = view.zone;
            let snap = |field: &str| {
                point(item, field)
                    .and_then(|p| view.snap(p))
                    .map_err(|error| format!("{name}[{index}].{field}: {error}"))
            };
            if name == "dimensions" {
                let axis = match field(item, "axis", "x")? {
                    "x" => 0,
                    "y" => 1,
                    _ => return Err("Drawing dimension axis must be x or y in its view".into()),
                };
                let a = snap("from")?;
                let b = snap("to")?;
                let length = (a[axis] - b[axis]).abs();
                if length <= 1e-7 {
                    return Err("Drawing dimension has zero length".into());
                }
                let mut label = format!("{length:.decimals$}");
                if let Some(tol) = item.get("tolerance") {
                    label.push(' ');
                    label.push_str(tol.as_str().ok_or("Dimension tolerance must be text")?);
                }
                let at = item["at"]
                    .as_f64()
                    .ok_or("Dimension at must locate the line in view coordinates (mm)")?;
                let line_at = view.point([at, at])[1 - axis];
                let (min, max) = if axis == 0 {
                    (top + 5., bottom - 2.)
                } else {
                    (left + 2. + approx_width(&label, 3.), right - 2.)
                };
                if !(min..=max).contains(&line_at) {
                    if min > max {
                        return Err(format!(
                            "{name}[{index}]: dimension label is too wide for the {view_name} view"
                        ));
                    }
                    let a = view.model_point([min, min])[1 - axis];
                    let b = view.model_point([max, max])[1 - axis];
                    return Err(format!(
                        "{name}[{index}].at: {view_name} dimension falls outside its view at {} mm. Allowed range {} to {} mm at this scale",
                        num(at),
                        num(a.min(b)),
                        num(a.max(b))
                    ));
                }
                sheet.dimension(view.point(a), view.point(b), axis, line_at, &label, right);
                sheet.record_dimension(
                    view,
                    start,
                    "linear",
                    length,
                    &[view.point(a), view.point(b)],
                );
            } else {
                let offset = point(item, "offset_mm")?;
                let mut diameter = None;
                let (target, label) = if item.get("bore_center").is_some() {
                    if item.get("text").is_some() || item.get("anchor").is_some() {
                        return Err(
                            "A measured bore callout generates its own anchor and text".into()
                        );
                    }
                    let center = point(item, "bore_center")?;
                    let (u, v, axis) = match view.projection {
                        "top" => (0, 1, 2),
                        "front" => (0, 2, 1),
                        _ => (1, 2, 0),
                    };
                    let matches: Vec<_> = bores
                        .iter()
                        .filter(|b| {
                            b.axis == axis
                                && (b.start[u] + bounds[u] - center[0])
                                    .hypot(b.start[v] + bounds[v] - center[1])
                                    < 1e-5
                        })
                        .collect();
                    let mut matches = matches;
                    matches.sort_by(|a, b| a.start[axis].total_cmp(&b.start[axis]));
                    let index =
                        match item.get("segment") {
                            Some(n) => {
                                n.as_u64()
                                    .filter(|&i| i > 0)
                                    .ok_or("Bore segment is a one-based index")?
                                    as usize
                                    - 1
                            }
                            None if matches.len() > 1 => return Err(
                                "Coaxial bores require a segment index, numbered from the low end"
                                    .into(),
                            ),
                            None => 0,
                        };
                    let b = matches
                        .get(index)
                        .ok_or("No matching complete bore at bore_center and segment")?;
                    let through = b.start[axis].abs() < 1e-6
                        && (b.length - (bounds[axis + 3] - bounds[axis])).abs() < 1e-6;
                    let mut label = format!("Ø{:.decimals$}", b.diameter);
                    if let Some(thread) = item.get("thread") {
                        label = thread
                            .as_str()
                            .filter(|s| !s.trim().is_empty())
                            .ok_or("Thread designation must be nonempty text")?
                            .to_owned();
                        if item.get("fit").is_some() {
                            return Err("Specify thread class in the thread designation".into());
                        }
                        match item.get("thread_depth") {
                            Some(d) if d.as_str()==Some("through") && through =>label.push_str(" THRU"),
                            Some(d) if d.as_f64().is_some_and(|n|n>0. && n<=b.length+1e-6)=>{
                                write!(label," x {:.decimals$} DEEP",d.as_f64().unwrap()).unwrap();
                            }
                            _=>return Err("Thread depth must fit the bore segment, or be 'through' for a through bore".into())
                        }
                    } else {
                        if let Some(fit) = item.get("fit") {
                            label.push(' ');
                            label.push_str(fit.as_str().ok_or("Bore fit must be text")?);
                        }
                        if through {
                            label.push_str(" THRU");
                        } else {
                            write!(label, " x {:.decimals$} LONG", b.length).unwrap();
                        }
                    }
                    if let Some(tol) = item.get("tolerance") {
                        label.push(' ');
                        label.push_str(tol.as_str().ok_or("Callout tolerance must be text")?);
                    }
                    let pc = view.point(center);
                    let len = offset[0].hypot(offset[1]);
                    if len < 4. {
                        return Err(
                            "Callout offset_mm must allow a leader at least 4 mm long".into()
                        );
                    }
                    let r = b.diameter * view.scale / 2.;
                    let target = [pc[0] + r * offset[0] / len, pc[1] + r * offset[1] / len];
                    if item.get("thread").is_none() {
                        diameter = Some((b.diameter, pc));
                    }
                    sheet.line([pc[0] - r - 1., pc[1]], [pc[0] + r + 1., pc[1]], 0.13);
                    sheet.line([pc[0], pc[1] - r - 1.], [pc[0], pc[1] + r + 1.], 0.13);
                    (target, label)
                } else {
                    (
                        view.point(snap("anchor")?),
                        field(item, "text", "")?.to_owned(),
                    )
                };
                let end = [target[0] + offset[0], target[1] + offset[1]];
                if label.is_empty()
                    || end[0] < left + 2.
                    || end[1] < top + 5.
                    || end[1] > bottom - 2.
                {
                    return Err("Callout is empty or outside its view".into());
                }
                sheet.leader(target, end)?;
                sheet.field([end[0] + 1., end[1]], 3., &label, right - end[0] - 3.)?;
                if let Some((value, center)) = diameter {
                    sheet.record_dimension(view, start, "diameter", value, &[center, target]);
                }
            }
        }
    }
    Ok(())
}

fn rows(spec: &Value, key: &str, width: f64, size: f64) -> Result<Vec<String>> {
    let Some(data) = spec.get(key) else {
        return Ok(Vec::new());
    };
    let items = data
        .as_array()
        .ok_or_else(|| format!("drawing.{key} must be an array of strings"))?;
    let mut result = Vec::new();
    for (i, item) in items.iter().enumerate() {
        let text = item
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| format!("drawing.{key} entries must be nonempty text"))?;
        let mut line = format!("{}.", i + 1);
        for word in text.split_whitespace() {
            if approx_width(word, size) > width {
                return Err(format!("Drawing note exceeds available width: {word}"));
            }
            if approx_width(&format!("{line} {word}"), size) > width {
                result.push(line);
                line = String::new();
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        result.push(line);
    }
    Ok(result)
}

fn parts_list(
    sheet: &mut Sheet,
    spec: &Value,
    views: &[View],
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
) -> Result<()> {
    let entries = match spec.get("parts_list") {
        None | Some(Value::Bool(false)) => &[][..],
        Some(v) => v
            .as_array()
            .ok_or("The drawing parts list must contain prepared assembly rows")?
            .as_slice(),
    };
    let mut ids = std::collections::BTreeSet::new();
    if !entries.is_empty() {
        let w = right - left;
        let x = [
            left,
            left + 0.10 * w,
            left + 0.19 * w,
            left + 0.47 * w,
            right,
        ];
        sheet.text([left, top], 3.5, "PARTS LIST");
        for (xp, label) in x.iter().zip(["Item", "Qty", "Part number", "Description"]) {
            sheet.text([*xp, top + 7.], 3., label);
        }
        sheet.line([left, top + 9.], [right, top + 9.], 0.25);
        let mut y = top + 14.;
        for row in entries {
            let item = row["item"]
                .as_u64()
                .filter(|i| *i > 0)
                .ok_or("Invalid parts list item number")?;
            if !ids.insert(item) {
                return Err("Duplicate parts list item number".into());
            }
            let qty = row["quantity"]
                .as_u64()
                .filter(|n| *n > 0)
                .ok_or("Invalid parts list quantity")?;
            let number = row["number"].as_str().ok_or("Missing parts list number")?;
            let desc = row["description"]
                .as_str()
                .ok_or("Missing parts list description")?;
            if number.is_empty() || desc.is_empty() {
                return Err("Empty parts list number or description".into());
            }
            for (j, text) in [item.to_string(), qty.to_string(), number.to_string()]
                .iter()
                .enumerate()
            {
                sheet.field([x[j], y], 3., text, x[j + 1] - x[j] - 1.)?;
            }
            let width = right - x[3] - 1.;
            let mut line = String::new();
            for word in desc.split_whitespace() {
                let next = if line.is_empty() {
                    word.to_owned()
                } else {
                    format!("{line} {word}")
                };
                if !line.is_empty() && approx_width(&next, 3.) > width {
                    sheet.field([x[3], y], 3., &line, width)?;
                    y += 4.5;
                    line = word.to_owned();
                } else {
                    line = next;
                }
            }
            sheet.field([x[3], y], 3., &line, width)?;
            y += 5.;
        }
        if y > bottom {
            return Err("Parts list exceeds the available sheet area".into());
        }
    }
    if let Some(balloons) = spec.get("balloons") {
        let mut placed: Vec<(Point, f64)> = Vec::new();
        for balloon in balloons.as_array().ok_or("balloons must be an array")? {
            let item = balloon["item"]
                .as_u64()
                .filter(|i| ids.contains(i))
                .ok_or("Balloon needs an item on the parts list")?;
            let name = field(balloon, "view", "front")?;
            let view = views
                .iter()
                .find(|v| v.name == name)
                .ok_or("Unknown balloon view")?;
            let target = view.point(point(balloon, "anchor")?);
            let offset = point(balloon, "offset_mm")?;
            let len = offset[0].hypot(offset[1]);
            let label = item.to_string();
            let radius = 3.6f64.max(approx_width(&label, 3.3) * 0.5 + 1.4);
            if len < radius + 4. {
                return Err("Balloon offset is too short for the bubble and leader".into());
            }
            let ctr = [target[0] + offset[0], target[1] + offset[1]];
            let [l, t, r, b] = view.zone;
            if ctr[0] - radius < l
                || ctr[1] - radius < t
                || ctr[0] + radius > r
                || ctr[1] + radius > b
            {
                return Err(format!("Balloon {item} is outside its view area"));
            }
            if placed
                .iter()
                .any(|(p, r)| (ctr[0] - p[0]).hypot(ctr[1] - p[1]) < r + radius + 0.7)
            {
                return Err(format!("Balloon {item} overlaps another balloon"));
            }
            placed.push((ctr, radius));
            sheet.leader(
                target,
                [
                    ctr[0] - radius * offset[0] / len,
                    ctr[1] - radius * offset[1] / len,
                ],
            )?;
            let edge = (0..=48)
                .map(|k| {
                    let theta = std::f64::consts::TAU * k as f64 / 48.;
                    [ctr[0] + radius * theta.cos(), ctr[1] + radius * theta.sin()]
                })
                .collect();
            sheet.marks.push(Mark::Line(edge, 0.3, false));
            sheet.centred([ctr[0], ctr[1] + 1.15], 3.3, &label);
        }
    }
    Ok(())
}

#[derive(Debug)]
struct Bore {
    axis: usize,
    start: [f64; 3],
    diameter: f64,
    length: f64,
}

/// Only full, straight circular bore segments bounded by two perpendicular rings.
/// A counterbore therefore contributes a row for each diameter.
fn bores(shape: &Shape, bounds: [f64; 6]) -> Vec<Bore> {
    use cadrum::SurfaceKind;
    let mut found = Vec::new();
    for face in shape.0.iter().flat_map(|s| s.iter_face()) {
        let Some(surface) = face.surface() else {
            continue;
        };
        let SurfaceKind::Cylinder { radius } = surface.kind else {
            continue;
        };
        let axis_dir = surface.axis_z;
        let Some(axis) = (0..3).find(|&i| axis_dir[i].abs() > 1. - 1e-12) else {
            continue;
        };
        let mut ends = Vec::new();
        for edge in face.iter_edge() {
            let start = edge.start_point();
            if start.distance(edge.end_point()) < 1e-7 {
                ends.push(start[axis]);
            }
        }
        if ends.len() != 2 {
            continue;
        }
        let low = ends[0].min(ends[1]);
        let length = (ends[0] - ends[1]).abs();
        let area = std::f64::consts::TAU * radius * length;
        if length < 1e-7 || (face.area() - area).abs() > 1e-7 * area {
            continue;
        }
        let mut sample = surface.origin + radius * surface.axis_x;
        sample[axis] = low + length / 2.;
        let (hit, normal) = face.project(sample);
        let radial = hit - surface.origin;
        let radial = radial - axis_dir * radial.dot(axis_dir);
        if radial.dot(normal) > -0.9999 * radius {
            continue;
        }
        let mut start = surface.origin.to_array();
        start[axis] = low;
        for i in 0..3 {
            start[i] -= bounds[i];
        }
        found.push(Bore {
            axis,
            start,
            diameter: 2. * radius,
            length,
        });
    }
    found.sort_by(|a, b| {
        a.axis
            .cmp(&b.axis)
            .then_with(|| a.start[0].total_cmp(&b.start[0]))
            .then_with(|| a.start[1].total_cmp(&b.start[1]))
            .then_with(|| a.start[2].total_cmp(&b.start[2]))
            .then_with(|| a.diameter.total_cmp(&b.diameter))
    });
    found
}

fn bore_table(
    sheet: &mut Sheet,
    bores: &[Bore],
    x: f64,
    y: f64,
    w: f64,
    decimals: usize,
) -> Result<()> {
    sheet.text([x, y], 3.5, "AXIS-ALIGNED BORE SEGMENTS");
    sheet.text(
        [x, y + 6.],
        2.8,
        "XYZ from minimum planes. Length along positive axis.",
    );
    let cols = [0., 0.1, 0.28, 0.46, 0.64, 0.82];
    for (frac, label) in cols.iter().zip(["Axis", "X", "Y", "Z", "Dia", "Length"]) {
        sheet.text([x + frac * w, y + 13.], 3., label);
    }
    sheet.line([x, y + 14.5], [x + w, y + 14.5], 0.25);
    for (n, bore) in bores.iter().enumerate() {
        let row_y = y + 19. + 5. * n as f64;
        sheet.text([x, row_y], 3., ["X", "Y", "Z"][bore.axis]);
        let [x0, y0, z0] = bore.start;
        for (frac, value) in cols[1..]
            .iter()
            .zip([x0, y0, z0, bore.diameter, bore.length])
        {
            let value = if value.abs() < 0.5 * 10f64.powi(-(decimals as i32)) {
                0.
            } else {
                value
            };
            sheet.field(
                [x + frac * w, row_y],
                3.,
                &format!("{value:.decimals$}"),
                0.18 * w - 1.,
            )?;
        }
    }
    Ok(())
}

fn layout(
    shape: &Shape,
    bores: &[Bore],
    section: Option<&Section>,
    spec: &Value,
    collect_dimensions: bool,
) -> Result<Sheet> {
    let [w, h] = match field(spec, "paper", "A3")? {
        "A3" => [420., 297.],
        "A4" => [297., 210.],
        _ => return Err("Drawing paper must be A3 or A4".into()),
    };
    let decimals = match spec.get("precision") {
        None => 2,
        Some(v) => v
            .as_u64()
            .filter(|v| *v <= 6)
            .ok_or("Drawing precision must be 0 to 6 decimal places")? as usize,
    };
    let bounds = shape.bounds();
    let mut sheet = Sheet {
        size: [w, h],
        marks: vec![],
        dimension_capture: collect_dimensions.then(|| DimensionCapture::new(bounds, section)),
    };
    let [x, y, z, x2, y2, z2] = bounds;
    let (sx, sy, sz) = (x2 - x, y2 - y, z2 - z);
    if ![sx, sy, sz].iter().all(|v| v.is_finite() && *v > 0.) {
        return Err("Drawing requires a nonempty solid".into());
    }
    let footer = h - 36.;
    let split = 8. + (w - 16.) * 0.55;
    let mid = (8. + footer) / 2.;
    let notes = rows(spec, "notes", w - split - 14., 3.)?;
    if 10. + 5. * notes.len() as f64 > mid - 10. {
        return Err("Manufacturing notes exceed sheet capacity".into());
    }
    let limit = ((split - 8. - 44.) / sx)
        .min((w - 8. - split - 32.) / sy)
        .min((mid - 8. - 32.) / sy.max(sz));
    let base = 10f64.powf(limit.log10().floor());
    let auto_scale = [1., 2., 2.5, 5.]
        .into_iter()
        .map(|k| k * base)
        .rfind(|v| *v <= limit)
        .unwrap_or(limit);
    let scale = spec.get("scale").map_or(Ok(auto_scale), |v| {
        v.as_f64().ok_or("Drawing scale must be numeric")
    })?;
    if !(scale > 0. && scale <= limit) {
        return Err(format!(
            "Drawing scale must be positive and fit the sheet (maximum {})",
            num(limit)
        ));
    }
    let third_angle = [
        ("top", [x, y, x2, y2], [8., 8., split, mid]),
        ("front", [x, z, x2, z2], [8., mid, split, footer]),
        ("right", [y, z, y2, z2], [split, mid, w - 8., footer]),
    ];
    let hidden_lines = boolean(spec, "hidden_lines", true)?;
    let extents = boolean(spec, "overall_dimensions", true)?;
    let mut views = Vec::new();
    for (name, [a, b, c, d], zone) in third_angle {
        let [left, top, right, bottom] = zone;
        let cut = section.filter(|s| s.view() == name);
        let view = View {
            name,
            projection: name,
            curves: if let Some(cut) = cut {
                cut.body.project(name)?
            } else {
                shape.project(name)?
            },
            model_center: [(a + c) / 2., (b + d) / 2.],
            paper_center: [(left + right) / 2. + 3., (top + bottom) / 2.],
            zone,
            scale,
        };
        if let Some(cut) = cut {
            cut.hatch(&view, &mut sheet)?;
        }
        view.geometry(&mut sheet, hidden_lines && cut.is_none())?;
        let top_left = view.point([a, d]);
        let bottom_left = view.point([a, b]);
        let top_right = view.point([c, d]);
        if extents && cut.is_none() {
            let section_view = section.map(Section::view);
            let horizontal = match name {
                "top" => Some(sx),
                "front" if section_view == Some("top") => Some(sx),
                "right" if section_view == Some("top") => Some(sy),
                _ => None,
            };
            let vertical = match name {
                "top" => Some(sy),
                "front" => Some(sz),
                "right" if section_view == Some("front") => Some(sz),
                _ => None,
            };
            if let Some(n) = horizontal {
                sheet.dimension(
                    top_left,
                    top_right,
                    0,
                    top_left[1] - 7.,
                    &format!("{n:.decimals$}"),
                    right,
                );
            }
            if let Some(n) = vertical {
                sheet.dimension(
                    top_left,
                    bottom_left,
                    1,
                    top_left[0] - 6.,
                    &format!("{n:.decimals$}"),
                    right,
                );
            }
        }
        if let Some(s) = section {
            s.indicate(&view, &mut sheet, [a, b, c, d]);
        }
        let label = if cut.is_some() {
            "SECTION A-A".to_owned()
        } else {
            name.to_uppercase()
        };
        sheet.centred([view.paper_center[0], bottom - 3.], 2.8, &label);
        views.push(view);
    }
    let detail_height = inset::add(
        &mut sheet,
        &mut views,
        spec,
        [split + 2., 9., w - 10., mid - 2.],
        hidden_lines,
        section.map(Section::view),
    )?;
    let inset_height = detail_height
        + isometric::add(
            &mut sheet,
            shape,
            spec,
            [split + 2., 9. + detail_height, w - 10., mid - 2.],
        )?;
    if 10. + 5. * notes.len() as f64 + inset_height > mid - 10. && !notes.is_empty() {
        return Err("Manufacturing notes exceed sheet area below the inset".into());
    }
    custom_annotations(&mut sheet, spec, &views, decimals, bores, bounds)?;
    detail::annotations(&mut sheet, spec, &views, shape, decimals)?;
    if !notes.is_empty() {
        sheet.text([split + 3., 16. + inset_height], 3.5, "MANUFACTURING NOTES");
        for (i, line) in notes.iter().enumerate() {
            sheet.text([split + 3., 23. + inset_height + i as f64 * 5.], 3., line);
        }
    }
    let mut table_y = if notes.is_empty() {
        16.
    } else {
        27. + notes.len() as f64 * 5.
    };
    table_y += inset_height;
    if boolean(spec, "bore_table", false)? && !bores.is_empty() {
        if table_y + 19. + 5. * (bores.len() - 1) as f64 >= mid - 1. {
            return Err("Drawing notes and bore table exceed the available area".into());
        }
        bore_table(
            &mut sheet,
            bores,
            split + 3.,
            table_y,
            w - split - 14.,
            decimals,
        )?;
        table_y += 24. + 5. * bores.len() as f64;
    }
    parts_list(
        &mut sheet,
        spec,
        &views,
        split + 3.,
        table_y,
        w - 11.,
        mid - 1.,
    )?;
    let border = [
        [8., 8.],
        [w - 8., 8.],
        [w - 8., h - 8.],
        [8., h - 8.],
        [8., 8.],
    ];
    sheet.marks.push(Mark::Line(border.to_vec(), 0.45, false));
    sheet.line([8., footer], [w - 8., footer], 0.4);
    sheet.line([split, footer], [split, h - 8.], 0.25);
    let title = field(spec, "title", field(spec, "ref", "Drawing")?)?;
    sheet.field([11., footer + 7.], 4.6, title, split - 14.)?;
    sheet.field(
        [11., footer + 15.],
        3.,
        &format!("Material: {}", field(spec, "material", "unspecified")?),
        split - 14.,
    )?;
    sheet.field(
        [11., footer + 23.],
        3.,
        &format!("Finish: {}", field(spec, "finish", "unspecified")?),
        split - 14.,
    )?;
    let number = field(spec, "number", field(spec, "id", "")?)?;
    sheet.field(
        [split + 3., footer + 7.],
        3.7,
        &format!("{number}    REV {}", field(spec, "revision", "-")?),
        w - split - 14.,
    )?;
    let ratio = scale_label(scale);
    let sheet_index = |key: &str| match spec.get(key) {
        Some(v) => v
            .as_u64()
            .filter(|&n| n > 0)
            .ok_or_else(|| format!("{key} must be a positive integer")),
        None => Ok(1),
    };
    let sheet_number = sheet_index("sheet_number")?;
    let sheet_count = sheet_index("sheet_count")?;
    if sheet_number > sheet_count {
        return Err("sheet_number exceeds sheet_count".into());
    }
    sheet.field(
        [split + 3., footer + 15.],
        3.,
        &format!("Third-angle    mm    {ratio}    Sheet {sheet_number}/{sheet_count}"),
        w - split - 14.,
    )?;
    sheet.field(
        [split + 3., footer + 23.],
        3.,
        &format!(
            "General tolerance: {}",
            field(spec, "tolerance", "unspecified")?
        ),
        w - split - 14.,
    )?;
    Ok(sheet)
}

/// Geometry and layout are evaluated once for both formats. PDF encoding can
/// fail independently if a supplied character falls outside the built-in font.
pub struct PreparedSheet {
    sheet: Sheet,
    svg: Vec<u8>,
    pdf: Result<Vec<u8>>,
}

fn scale_label(scale: f64) -> String {
    if scale >= 1. {
        format!("{}:1", num(scale))
    } else {
        format!("1:{}", num(1. / scale))
    }
}

fn prepare_layout(shape: &Shape, spec: &Value, collect_dimensions: bool) -> Result<Sheet> {
    let bounds = shape.bounds();
    let bore_leaders = spec["callouts"]
        .as_array()
        .is_some_and(|items| items.iter().any(|i| i.get("bore_center").is_some()));
    let bores = if boolean(spec, "bore_table", false)? || bore_leaders {
        bores(shape, bounds)
    } else {
        vec![]
    };
    let section = match (spec.get("section"), spec.get("section_y")) {
        (Some(_), Some(_)) => return Err("Specify only one cutting plane".into()),
        (Some(def), None) => {
            let axis = match def["axis"].as_str() {
                Some("x") => 0,
                Some("y") => 1,
                Some("z") => 2,
                _ => return Err("section.axis must be x, y or z".into()),
            };
            Some(Section::cut(
                shape,
                axis,
                def["at"]
                    .as_f64()
                    .ok_or("section.at requires a model coordinate in mm")?,
            )?)
        }
        (None, Some(y)) => Some(Section::cut(
            shape,
            1,
            y.as_f64()
                .ok_or("section_y requires a model coordinate in mm")?,
        )?),
        _ => None,
    };
    layout(shape, &bores, section.as_ref(), spec, collect_dimensions)
}

pub(crate) fn model_dimensions(
    shape: &Shape,
    spec: &Value,
) -> Result<Vec<crate::viewer_dimensions::LocalDimension>> {
    Ok(prepare_layout(shape, spec, true)?
        .dimension_capture
        .expect("requested dimension capture")
        .dimensions)
}

pub fn render(shape: &Shape, spec: &Value) -> Result<PreparedSheet> {
    let sheet = prepare_layout(shape, spec, false)?;
    Ok(PreparedSheet {
        svg: svg(&sheet),
        pdf: pdf(&sheet),
        sheet,
    })
}

/// Prepare the same dimensioned shop sheet for export and read-only inspection.
pub fn project_sheet(
    project: &crate::project::Project,
    model: &crate::project::Model,
    drawing: &Value,
) -> anyhow::Result<PreparedSheet> {
    use anyhow::Context;
    let spec = crate::project::resolve_drawing(project, drawing)?;
    let (shape, spec) = crate::assembly_sheet::prepare(project, model, &spec)?;
    render(&shape, &spec)
        .map_err(anyhow::Error::msg)
        .with_context(|| format!("Drawing {}", drawing["id"].as_str().unwrap_or("?")))
}

impl PreparedSheet {
    pub(crate) fn svg_bytes(&self) -> &[u8] {
        &self.svg
    }
    pub fn validate_formats(&self) -> Result<()> {
        self.pdf.as_ref().map(|_| ()).map_err(Clone::clone)
    }

    /// Atomically replace one output using the prepared bytes for its extension.
    pub fn write(&self, path: &Path) -> Result<()> {
        let ext = path
            .extension()
            .and_then(|v| v.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let dxf;
        let data = match ext.as_str() {
            "dxf" => {
                dxf = dxf_sheet::encode(&self.sheet)?;
                &dxf
            }
            "svg" => &self.svg,
            "pdf" => self.pdf.as_ref().map_err(Clone::clone)?,
            _ => return Err("Drawing output must end in .svg, .pdf or .dxf".into()),
        };
        let dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut out = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
        out.write_all(data)
            .and_then(|_| out.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        out.persist(path)
            .map_err(|e| format!("Writing {}: {e}", path.display()))?;
        Ok(())
    }
}

pub fn export_drawing(shape: &Shape, spec: &Value, path: &Path) -> Result<()> {
    render(shape, spec)?.write(path)
}
