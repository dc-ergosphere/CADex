//! Straight rectangular hollow-section stock, including radius corners and
//! independent single-plane saw mitres. Stock length is shared by geometry
//! generation and the fabrication cut list.
use crate::{
    parts::{geometric_number, geometric_value, value},
    project::{Model, Project, evaluated_spec},
};
use anyhow::{Context, Result, ensure};
use cadrum::{DVec3, Edge, Solid};
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::Path,
};

struct Stock {
    width: f64,
    height: f64,
    wall: f64,
    radius: f64,
    length: f64,
    start_deg: f64,
    end_deg: f64,
}

impl Stock {
    fn parse(feature: &Value, params: &Value) -> Result<Self> {
        let n = |name: &str| {
            geometric_value(&feature[name], params).with_context(|| format!("tube_member.{name}"))
        };
        let wall = n("wall")?;
        let s = Self {
            width: n("width")?,
            height: n("height")?,
            wall,
            length: n("length")?,
            radius: feature
                .get("outside_radius")
                .map(|v| geometric_value(v, params))
                .transpose()?
                .unwrap_or(2. * wall),
            start_deg: feature
                .get("start_miter_deg")
                .map(|v| value(v, params))
                .transpose()?
                .unwrap_or(0.),
            end_deg: feature
                .get("end_miter_deg")
                .map(|v| value(v, params))
                .transpose()?
                .unwrap_or(0.),
        };
        let side = s.width.min(s.height);
        ensure!(
            wall > 1e-7 && side - 2. * wall > 1e-7,
            "RHS requires a positive wall and open inner section"
        );
        ensure!(
            s.radius >= 0. && side - 2. * s.radius > 1e-7,
            "RHS radius must leave a straight face on each side"
        );
        ensure!(
            s.start_deg.abs() < 90. && s.end_deg.abs() < 90.,
            "Saw mitre angles must lie between -90 and +90 degrees"
        );
        ensure!(
            s.minimum_length() > 1e-7,
            "Start and end cut planes intersect inside the stock"
        );
        geometric_number(s.blank_length() + 2.)
            .context("Saw envelope exceeds kernel resolution")?;
        Ok(s)
    }
    fn start_slope(&self) -> f64 {
        self.start_deg.to_radians().tan()
    }
    fn end_slope(&self) -> f64 {
        self.end_deg.to_radians().tan()
    }
    fn minimum_length(&self) -> f64 {
        self.length - self.width / 2. * (self.end_slope() - self.start_slope()).abs()
    }
    fn blank_length(&self) -> f64 {
        self.length + self.width / 2. * (self.start_slope().abs() + self.end_slope().abs())
    }
}

fn rounded_blank(lo: DVec3, hi: DVec3, r: f64) -> Result<Solid> {
    let block = Solid::cube(lo, hi);
    if r <= 1e-7 {
        return Ok(block);
    }
    let length_edges = block
        .iter_edge()
        .filter(|e| (e.start_point().x - e.end_point().x).abs() > 1e-7);
    Ok(block.fillet_edges(r, length_edges)?)
}

pub fn tube_member(feature: &Value, params: &Value) -> Result<Solid> {
    let s = Stock::parse(feature, params)?;
    let half = s.width / 2.;
    let mitered = s.start_deg != 0. || s.end_deg != 0.;
    let extra = if mitered { 1. } else { 0. };
    let xmin = -half * s.start_slope().abs() - extra;
    let xmax = s.length + half * s.end_slope().abs() + extra;
    let outer = rounded_blank(
        DVec3::new(xmin, 0., 0.),
        DVec3::new(xmax, s.width, s.height),
        s.radius,
    )?;
    let inner = rounded_blank(
        DVec3::new(xmin - 1., s.wall, s.wall),
        DVec3::new(xmax + 1., s.width - s.wall, s.height - s.wall),
        (s.radius - s.wall).max(0.),
    )?;
    let tube = (&outer - &inner).build()?;
    if !mitered {
        return Ok(tube);
    }
    let pad = (s.minimum_length() / (4. * (1. + (s.end_slope() - s.start_slope()).abs()))).min(1.);
    let corners = [
        (false, -pad),
        (true, -pad),
        (true, s.width + pad),
        (false, s.width + pad),
    ]
    .map(|(end, y)| {
        let x = if end {
            s.length + (y - half) * s.end_slope()
        } else {
            (y - half) * s.start_slope()
        };
        DVec3::new(x, y, -1.)
    });
    for p in &corners {
        geometric_number(p.x)?;
        geometric_number(p.y)?;
    }
    let edges = (0..4)
        .map(|i| Edge::line(corners[i], corners[(i + 1) % 4]))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let envelope = Solid::extrude(&edges, DVec3::Z * (s.height + 2.))?;
    Ok((&tube * &envelope).build()?)
}

/// Count model occurrences by part mark. Each row describes the original
/// saw blank, including material subsequently removed by machining features.
pub fn cut_list(p: &Project, model: &Model, id: &str) -> Result<Value> {
    let mut rows = Vec::new();
    for (id, qty) in crate::purchasing::Order::for_object(model, id)?.quantities {
        if model.purchases().contains_key(id) {
            continue;
        }
        let part = p
            .parts
            .iter()
            .find(|s| s["id"] == id)
            .context("Missing member definition")?;
        let spec = evaluated_spec(p, part)?;
        let blank = &spec["features"][0];
        if !matches!(blank["op"].as_str(), Some("tube_member" | "bent_tube")) {
            continue;
        }
        rows.push(member_cut_row(p, &spec, id, qty as u64)?);
    }
    Ok(json!(rows))
}

/// Original saw setup, shared by cut-list generation and package audit.
pub(crate) fn member_cut_row(p: &Project, spec: &Value, id: &str, qty: u64) -> Result<Value> {
    if spec["features"][0]["op"] == "bent_tube" {
        let mut row = crate::tube_routing::part_schedule(p, spec, qty)?;
        let fields = row.as_object_mut().context("Expected tube setup object")?;
        fields.remove("operations");
        fields.remove("feature");
        fields.remove("coordinate_frame");
        fields.remove("roll_convention");
        fields.insert("centerline_mm".into(), fields["stock_length_mm"].clone());
        fields.insert("section".into(), json!("round_bent_tube"));
        return Ok(row);
    }
    let s = Stock::parse(&spec["features"][0], &spec["parameters"])?;
    let material = spec["material_id"]
        .as_str()
        .and_then(|k| p.materials.get(k));
    let number = p
        .drawings
        .iter()
        .find(|sheet| sheet["ref"] == id)
        .and_then(|sheet| sheet.get("number"));
    let number = crate::project::drawing_number(number, &spec["parameters"], id)?;
    Ok(json!({"ref":id,"mark":number,"quantity":qty,
            "section":"RHS","width_mm":s.width,"height_mm":s.height,"wall_mm":s.wall,"outside_radius_mm":s.radius,
            "material":material.map(|m|&m.name),"centerline_mm":s.length,"stock_length_mm":s.blank_length(),
            "start_miter_deg":s.start_deg,"end_miter_deg":s.end_deg,"total_stock_mm":s.blank_length()*qty as f64}))
}

pub fn write_cut_list(rows: &Value, path: &Path) -> Result<()> {
    let mut fields = vec![
        "mark",
        "ref",
        "quantity",
        "material",
        "section",
        "width_mm",
        "height_mm",
        "wall_mm",
        "outside_radius_mm",
        "centerline_mm",
        "stock_length_mm",
        "start_miter_deg",
        "end_miter_deg",
        "total_stock_mm",
    ];
    if rows
        .as_array()
        .is_some_and(|rows| rows.iter().any(|r| r["section"] == "round_bent_tube"))
    {
        fields.extend(["outer_diameter_mm", "straight_length_mm", "bend_length_mm"]);
    }
    let mut out = BufWriter::new(File::create(path)?);
    writeln!(out, "{}", fields.join(","))?;
    for row in rows.as_array().context("Expected cut list rows")? {
        let cells = fields
            .iter()
            .map(|f| match &row[*f] {
                Value::Null => String::new(),
                Value::String(s) => format!("\"{}\"", s.replace('"', "\"\"")),
                v => v.to_string(),
            })
            .collect::<Vec<_>>();
        writeln!(out, "{}", cells.join(","))?;
    }
    out.flush()?;
    Ok(())
}
