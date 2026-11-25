use super::{Sheet, approx_width, pdf};
use crate::first_article::{Characteristic, Plan};
use anyhow::{Result, ensure};
use serde_json::Value;
use std::io::Cursor;

impl Sheet {
    pub(super) fn inspection_dimension(
        &mut self,
        spec: &Value,
        label: &mut String,
        kind: &str,
        value: f64,
        precision: usize,
        view: &str,
    ) -> super::Result<()> {
        let Some(c) = Characteristic::from_dimension(spec, kind, value, precision, view)
            .map_err(|e| format!("{e:#}"))?
        else {
            return Ok(());
        };
        if self.inspection.iter().any(|other| other.id == c.id) {
            return Err(format!("Duplicate inspection characteristic {}", c.id));
        }
        label.push_str(&c.annotation());
        self.inspection.push(c);
        Ok(())
    }
}

fn wrap(s: &str, width: f64, size: f64, max: usize) -> Result<Vec<String>> {
    let mut lines = Vec::<String>::new();
    for word in s.split_whitespace() {
        ensure!(
            approx_width(word, size) <= width,
            "Inspection form text exceeds its column width: {word}"
        );
        if let Some(last) = lines.last_mut()
            && approx_width(&format!("{last} {word}"), size) <= width
        {
            last.push(' ');
            last.push_str(word);
        } else {
            lines.push(word.into())
        }
    }
    ensure!(
        lines.len() <= max,
        "Inspection form text exceeds its row capacity: {s}"
    );
    Ok(lines)
}

const PER_PAGE: usize = 6;
fn page(plan: &Plan, rows: &[Characteristic], i: usize, n: usize) -> Result<pdf::Page> {
    let mut s = Sheet {
        size: [297., 210.],
        marks: vec![],
        dimension_capture: None,
        inspection: vec![],
    };
    let field = |s: &mut Sheet, p, size, t: &str, width| {
        s.field(p, size, t, width).map_err(anyhow::Error::msg)
    };
    let margins = [8., 289.];
    s.line([8., 8.], [289., 8.], 0.5);
    s.text([10., 17.], 5.4, "First-article inspection record");
    field(
        &mut s,
        [194., 17.],
        3.5,
        &format!("{}   Rev {}", plan.number, plan.drawing_revision),
        92.,
    )?;
    field(
        &mut s,
        [10., 25.],
        3.6,
        &format!("{}  /  {}", plan.subject, plan.title),
        278.,
    )?;
    field(
        &mut s,
        [10., 32.],
        2.65,
        &format!("Source SHA-256  {}", plan.source_revision),
        278.,
    )?;
    for (x, t, w) in [
        (10., "Article / serial", 65.),
        (104., "Inspector", 71.),
        (202., "Date", 66.),
    ] {
        s.text([x, 41.], 3., t);
        s.line([x + approx_width(t, 3.) + 2., 42.], [x + w, 42.], 0.2);
    }
    let y0 = 55.;
    let row_height = 20.;
    let xs = [8., 86., 155., 181., 207., 233., 289.];
    for (x, t) in xs.iter().zip([
        "Characteristic / view",
        "Nominal source / method",
        "Nominal",
        "Lower",
        "Upper",
        "Observed reading",
    ]) {
        s.text([x + 2., 52.], 2.95, t);
    }
    s.line([8., 46.], [289., 46.], 0.35);
    for &x in &xs {
        s.line([x, 46.], [x, y0 + row_height * rows.len() as f64], 0.16)
    }
    for sep in 0..=rows.len() {
        s.line(
            [margins[0], y0 + sep as f64 * row_height],
            [margins[1], y0 + sep as f64 * row_height],
            0.22,
        )
    }
    for (r, c) in rows.iter().enumerate() {
        let y = y0 + r as f64 * row_height + 4.7;
        field(
            &mut s,
            [10., y],
            3.2,
            &format!("[{}] {} / {}", c.id, c.kind, c.view),
            74.,
        )?;
        for (j, line) in wrap(&c.description, 74., 2.9, 2)?.into_iter().enumerate() {
            s.text([10., y + 5. + j as f64 * 4.], 2.9, line)
        }
        s.text([88., y], 2.95, c.provenance);
        for (j, line) in wrap(&c.method, 65., 2.65, 2)?.into_iter().enumerate() {
            s.text([88., y + 5. + j as f64 * 3.9], 2.65, line)
        }
        for (x, v) in [
            (155., c.printed_nominal.clone()),
            (181., c.lower_limit.to_string()),
            (207., c.upper_limit.to_string()),
        ] {
            field(&mut s, [x + 2., y], 3., &v, 22.)?;
            s.text([x + 2., y + 5.], 2.55, c.unit);
        }
    }
    s.text([10.,183.],3.1,"Record a reading from the identified article for each characteristic. Both numeric limits are inclusive.");
    s.text([10.,189.],2.8,"Drawing projection values use snapped print witnesses. Native cylindrical values use the measured CAD surface.");
    s.line([8., 195.], [289., 195.], 0.35);
    field(
        &mut s,
        [10., 201.],
        3.,
        &format!("Drawing ID  {}", plan.drawing),
        160.,
    )?;
    s.text([255., 201.], 3., format!("Page {} / {}", i + 1, n));
    pdf::page(&s).map_err(anyhow::Error::msg)
}
pub(crate) fn render(plan: &Plan) -> Result<Vec<u8>> {
    let count = plan.characteristics.len().div_ceil(PER_PAGE);
    let mut out = Cursor::new(Vec::new());
    pdf::document(
        &mut out,
        count,
        plan.characteristics
            .chunks(PER_PAGE)
            .enumerate()
            .map(|(i, rows)| page(plan, rows, i, count)),
    )?;
    Ok(out.into_inner())
}
