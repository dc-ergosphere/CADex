use super::{Mark, Point, Sheet, approx_width, pdf};
use crate::hole_map::{Map, Stage};
use std::{collections::BTreeSet, io::Cursor};

const ROWS: usize = 21;
struct Row {
    label: String,
    position: Option<Point>,
    geometry: String,
    span: String,
    end: String,
}
fn format_mm(n: f64) -> String {
    format!("{:.3}", if n.abs() < 0.0005 { 0. } else { n })
}

fn rows(m: &Map) -> Vec<Row> {
    let mut result = Vec::new();
    for h in &m.holes {
        let add = |s: Option<&Stage>, first: bool| {
            let geometry = s.map_or_else(
                || format!("Opening Ø{}", format_mm(h.entry_diameter_mm)),
                |s| {
                    if s.geometry == "cone" {
                        format!(
                            "Ø{}-{} / {:.1}°",
                            format_mm(s.start_diameter_mm),
                            format_mm(s.end_diameter_mm),
                            s.included_angle_deg.unwrap_or_default()
                        )
                    } else {
                        format!("Ø{}", format_mm(s.start_diameter_mm))
                    }
                },
            );
            Row {
                label: if first {
                    h.label.clone()
                } else {
                    String::new()
                },
                position: first.then_some(h.xy_mm),
                geometry,
                span: s
                    .map(|s| format!("{} - {}", format_mm(s.from_mm), format_mm(s.to_mm)))
                    .unwrap_or_default(),
                end: if first {
                    h.termination.replace('_', " ")
                } else {
                    String::new()
                },
            }
        };
        if h.stages.is_empty() {
            result.push(add(None, true));
        } else {
            result.extend(
                h.stages
                    .iter()
                    .enumerate()
                    .map(|(i, s)| add(Some(s), i == 0)),
            );
        }
        for t in &h.threads {
            result.push(Row {
                label: h.label.clone(),
                position: Some(h.xy_mm),
                geometry: t.designation.clone(),
                span: format!(
                    "{} - {}",
                    format_mm(t.full_thread_start_mm),
                    format_mm(t.full_thread_start_mm + t.full_thread_length_mm)
                ),
                end: "full thread".into(),
            });
        }
    }
    for o in &m.other_openings {
        result.push(Row {
            label: "-".into(),
            position: o.xy_mm,
            geometry: o
                .diameter_mm
                .map(|d| format!("Ø{}", format_mm(d)))
                .unwrap_or_default(),
            span: String::new(),
            end: match o.classification {
                "external_boss" => "boss / excluded",
                "annular_recess" => "annular recess",
                "blocked_approach" => "blocked",
                _ => "unrecognized",
            }
            .into(),
        });
    }
    result
}

struct Rect {
    lo: Point,
    hi: Point,
}
impl Rect {
    fn overlaps(&self, r: &Self) -> bool {
        self.lo[0] < r.hi[0] && self.hi[0] > r.lo[0] && self.lo[1] < r.hi[1] && self.hi[1] > r.lo[1]
    }
}
fn sketch(s: &mut Sheet, m: &Map, labels: &BTreeSet<&str>) -> super::Result<()> {
    let mut lo = [0_f64; 2];
    let mut hi = [0_f64; 2];
    for p in m.face_loops_mm.iter().flatten() {
        for i in 0..2 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    let scale = (166. / (hi[0] - lo[0]).max(1e-8)).min(156. / (hi[1] - lo[1]).max(1e-8));
    let xy = |p: Point| {
        [
            109. + (p[0] - (lo[0] + hi[0]) / 2.) * scale,
            144. - (p[1] - (lo[1] + hi[1]) / 2.) * scale,
        ]
    };
    for wire in &m.face_loops_mm {
        let pts = wire.iter().copied().map(xy).collect::<Vec<_>>();
        s.marks.push(Mark::Line(pts, 0.3, false));
    }
    let zero = xy([0., 0.]);
    for (end, text) in [
        ([zero[0] + 12., zero[1]], "+X"),
        ([zero[0], zero[1] - 12.], "+Y"),
    ] {
        s.line(zero, end, 0.4);
        let ax = if text == "+X" { 0 } else { 1 };
        let sign = if ax == 0 { 1. } else { -1. };
        s.arrow(end, ax, -sign);
        s.text([end[0] + 1., end[1] - 1.5], 2.7, text);
    }
    s.text([zero[0] - 6., zero[1] + 4.], 2.7, "0");
    let mut boxes = vec![Rect {
        lo: [zero[0] - 7., zero[1] - 17.],
        hi: [zero[0] + 19., zero[1] + 5.],
    }];
    let circular_boundaries: Vec<_> = m
        .holes
        .iter()
        .map(|h| (xy(h.xy_mm), h.entry_diameter_mm * scale / 2.))
        .chain(
            m.other_openings
                .iter()
                .filter_map(|o| Some((xy(o.xy_mm?), o.diameter_mm? * scale / 2.))),
        )
        .collect();
    for h in &m.holes {
        if !labels.contains(h.label.as_str()) {
            continue;
        }
        let p = xy(h.xy_mm);
        let width = approx_width(&h.label, 3.2);
        let mut placed = None;
        for radius in [6., 10., 15., 22., 30., 38.] {
            for [x, y] in [
                [1., -0.7],
                [-1., -0.7],
                [1., 0.8],
                [-1., 0.8],
                [0., -1.],
                [0., 1.],
                [1., 0.],
                [-1., 0.],
            ] {
                let q = [p[0] + radius * x, p[1] + radius * y];
                let rect = Rect {
                    lo: [q[0] - 0.8, q[1] - 3.6],
                    hi: [q[0] + width + 0.8, q[1] + 0.8],
                };
                if rect.lo[0] < 13. || rect.hi[0] > 208. || rect.lo[1] < 45. || rect.hi[1] > 239. {
                    continue;
                }
                if boxes.iter().any(|r| r.overlaps(&rect))
                    || circular_boundaries.iter().any(|(p, radius)| {
                        let dx = p[0] - p[0].clamp(rect.lo[0], rect.hi[0]);
                        let dy = p[1] - p[1].clamp(rect.lo[1], rect.hi[1]);
                        dx.hypot(dy) < radius + 0.6
                    })
                {
                    continue;
                }
                placed = Some((q, rect));
                break;
            }
            if placed.is_some() {
                break;
            }
        }
        let (q, rect) = placed
            .ok_or_else(|| format!("Cannot place a legible {} label in the setup view", h.label))?;
        let target = [q[0].clamp(rect.lo[0], rect.hi[0]), q[1] - 1.6];
        s.line(p, target, 0.16);
        s.text(q, 3.2, &h.label);
        boxes.push(rect);
    }
    Ok(())
}

pub(super) struct Chart(Vec<Row>);

impl Chart {
    pub(super) fn new(m: &Map) -> Self {
        Self(rows(m))
    }
    pub(super) fn count(&self) -> usize {
        self.0.len().max(1).div_ceil(ROWS)
    }
    pub(super) fn page(&self, m: &Map, index: usize) -> anyhow::Result<pdf::Page> {
        let sheet = setup_sheet(m, &self.0, index, self.count()).map_err(anyhow::Error::msg)?;
        pdf::page(&sheet).map_err(anyhow::Error::msg)
    }
}

pub(super) fn render(m: &Map) -> super::Result<Vec<u8>> {
    let chart = Chart::new(m);
    let count = chart.count();
    let pages = (0..count).map(|i| chart.page(m, i));
    let mut buffer = Cursor::new(Vec::new());
    pdf::document(&mut buffer, count, pages).map_err(|e| e.to_string())?;
    Ok(buffer.into_inner())
}

fn setup_sheet(m: &Map, rows: &[Row], page: usize, count: usize) -> super::Result<Sheet> {
    let mut s = Sheet {
        size: [420., 297.],
        marks: Vec::new(),
        dimension_capture: None,
        inspection: Vec::new(),
    };
    for (a, b) in [
        ([8., 8.], [412., 8.]),
        ([412., 8.], [412., 289.]),
        ([412., 289.], [8., 289.]),
        ([8., 289.], [8., 8.]),
        ([8., 35.], [412., 35.]),
        ([214., 35.], [214., 245.]),
        ([8., 245.], [412., 245.]),
    ] {
        s.line(a, b, 0.35);
    }
    s.field([13., 18.], 5., &m.title, 261.)?;
    s.field(
        [13., 29.],
        3.2,
        &format!("{}  /  {}", m.subject, m.occurrence),
        260.,
    )?;
    s.field([282., 19.], 4.5, &m.number, 122.)?;
    s.text(
        [282., 29.],
        3.2,
        format!("Machining setup    Sheet {} / {}", page + 1, count),
    );
    let part = &rows[(page * ROWS).min(rows.len())..((page + 1) * ROWS).min(rows.len())];
    // A continuation stage can start a new page. Repeat the hole ID
    // across the page boundary so its location stays identifiable.
    let mut active = rows[..(page * ROWS).min(rows.len())]
        .iter()
        .rev()
        .find(|r| !r.label.is_empty())
        .map(|r| r.label.as_str())
        .unwrap_or("");
    let mut labels = BTreeSet::new();
    for r in part {
        if !r.label.is_empty() {
            active = &r.label;
        }
        labels.insert(active);
    }
    sketch(&mut s, m, &labels)?;
    let xs = [219., 234., 256., 278., 332., 374.];
    for (x, text) in xs.into_iter().zip([
        "Hole",
        "X",
        "Y",
        "Diameter / angle",
        "Depth from - to",
        "Termination",
    ]) {
        s.text([x, 46.], 3., text);
    }
    s.line([218., 49.], [407., 49.], 0.25);
    let mut previous = rows[..(page * ROWS).min(rows.len())]
        .iter()
        .rev()
        .find(|r| !r.label.is_empty());
    for (i, row) in part.iter().enumerate() {
        if !row.label.is_empty() {
            previous = Some(row);
        }
        let identity = if i == 0 && row.label.is_empty() {
            previous.unwrap_or(row)
        } else {
            row
        };
        let pos = identity
            .position
            .map(|p| p.map(format_mm))
            .unwrap_or_default();
        let fields = [
            if m.position_inspection
                .as_ref()
                .is_some_and(|p| p.holes.contains(&identity.label))
            {
                format!("{}*", identity.label)
            } else {
                identity.label.clone()
            },
            pos[0].clone(),
            pos[1].clone(),
            row.geometry.clone(),
            row.span.clone(),
            identity.end.clone(),
        ];
        let widths = [14., 20., 20., 51., 40., 32.];
        for ((x, w), text) in xs.into_iter().zip(widths).zip(fields) {
            s.field([x, 57. + i as f64 * 8.7], 2.75, &text, w)?;
        }
    }
    s.text([13.,254.],3.3,"View along -Z    +X right    +Y up    Coordinates and depths in mm    Depth increases into material");
    if let Some(pattern) = &m.position_inspection {
        let limit = pattern.diametrical_limit_mm;
        let value = [limit.to_string(), format!("{limit:e}")]
            .into_iter()
            .min_by_key(String::len)
            .unwrap();
        s.field(
            [217., 254.],
            3.3,
            &format!("* Planar center position: diameter {value} mm at machine XY"),
            190.,
        )?;
    }
    let v = |a: [f64; 3]| {
        format!(
            "({})",
            a.map(|n| format!("{:.6}", if n.abs() < 0.5e-6 { 0. } else { n }))
                .join(", ")
        )
    };
    s.field(
        [13., 264.],
        3.2,
        &format!("Machine zero in {}  {}", m.subject, v(m.frame.origin_mm)),
        390.,
    )?;
    s.field(
        [13., 274.],
        3.,
        &format!(
            "X {}     Y {}     Z outward {}",
            v(m.frame.x_axis),
            v(m.frame.y_axis),
            v(m.frame.z_axis)
        ),
        390.,
    )?;
    s.text([13.,284.],2.8,"Table rounded to 0.001 mm. Each stage gives entry and end depths from machine zero. See companion CSV for coordinates.");
    Ok(s)
}
