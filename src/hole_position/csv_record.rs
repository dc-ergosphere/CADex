use super::{
    Coordinates, Plan, Position, Report, Target,
    registration::{Axes, SignedRoot, compare},
};
use crate::{
    exact_decimal::decimal,
    hole_map::{Frame, coordinate_text},
    inspection_record::{RecordedInput, measured},
    parts::geometric_number,
};
use anyhow::{Context, Result, ensure};
use glam::DVec3;
use num_rational::BigRational;
use num_traits::ToPrimitive;
use serde::{Deserialize, Serialize};
use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
    io::Read,
};

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    record: String,
    source_revision: String,
    setup: String,
    setup_number: String,
    subject: String,
    occurrence: String,
    coordinates: String,
    article: String,
    inspector: String,
    hole: String,
    nominal_x_mm: String,
    nominal_y_mm: String,
    diametrical_limit_mm: String,
    x: String,
    y: String,
    z: String,
}
impl Row {
    fn new(p: &Plan, coords: Coordinates, kind: &str) -> Self {
        Self {
            record: kind.into(),
            source_revision: p.source_revision.clone(),
            setup: p.setup.clone(),
            setup_number: p.setup_number.clone(),
            subject: p.subject.clone(),
            occurrence: p.occurrence.clone(),
            coordinates: coords.name().into(),
            ..Default::default()
        }
    }
    fn values(&self) -> [&str; 3] {
        [self.x.trim(), self.y.trim(), self.z.trim()]
    }
}
fn axes(f: &Frame) -> [(&'static str, [f64; 3]); 3] {
    [
        ("origin", f.origin_mm),
        ("x_direction", f.x_axis),
        ("normal", f.z_axis),
    ]
}
pub(super) fn template(p: &Plan, mode: Coordinates) -> Result<Vec<u8>> {
    let mut csv = csv::Writer::from_writer(Vec::new());
    csv.serialize(Row::new(p, mode, "form"))?;
    for (name, coords) in axes(&p.setup_frame) {
        let mut r = Row::new(p, mode, &format!("setup_{name}"));
        [r.x, r.y, r.z] = coords.map(coordinate_text);
        csv.serialize(r)?;
    }
    if mode == Coordinates::MeasuredXyz {
        for (name, _) in axes(&p.setup_frame) {
            csv.serialize(Row::new(p, mode, &format!("datum_{name}")))?
        }
    }
    for t in &p.targets {
        let mut r = Row::new(p, mode, "hole");
        r.hole = t.hole.clone();
        [r.nominal_x_mm, r.nominal_y_mm] = t.nominal_xy_mm.map(coordinate_text);
        r.diametrical_limit_mm = p.diametrical_limit_mm.to_string();
        csv.serialize(r)?;
    }
    Ok(csv.into_inner()?)
}

type Number = (BigRational, f64);
fn number(s: &str) -> Result<Number> {
    let n = measured(s)?;
    geometric_number(n.1)?;
    Ok(n)
}
fn vector(row: &Row) -> Result<[Number; 3]> {
    let [a, b, c] = row.values();
    Ok([number(a)?, number(b)?, number(c)?])
}
fn matches(s: &str, value: f64) -> bool {
    number(s).is_ok_and(|n| n.0 == decimal(value))
}

#[derive(Serialize)]
pub(super) struct MeasuredFrame {
    pub frame: Frame,
    pub supplied_x_direction: [f64; 3],
    pub supplied_normal: [f64; 3],
}
struct Registration {
    evidence: MeasuredFrame,
    exact: Axes,
}
fn direction(v: [f64; 3]) -> Result<DVec3> {
    let v = DVec3::from_array(v);
    let scale = v.abs().max_element();
    ensure!(
        scale > 0. && scale.is_finite(),
        "Measured datum direction must be nonzero and finite"
    );
    Ok((v / scale).normalize())
}
impl Registration {
    fn new(datum: &BTreeMap<String, Row>) -> Result<Self> {
        let get = |k: &str| -> Result<[Number; 3]> {
            vector(datum.get(k).with_context(|| format!("Missing {k} row"))?)
                .with_context(|| format!("Incomplete or invalid measured frame {k}"))
        };
        let origin = get("datum_origin")?;
        let origin_mm = origin.clone().map(|n| n.1);
        let raw_x = get("datum_x_direction")?;
        let raw_norm = get("datum_normal")?;
        let xdir = raw_x.each_ref().map(|n| n.1);
        let norm = raw_norm.each_ref().map(|n| n.1);
        let z = direction(norm)?;
        let x = direction(xdir)?;
        let projected = x - z * x.dot(z);
        ensure!(
            projected.length() > 1e-6,
            "Measured datum X direction is parallel or nearly parallel to its supplied normal"
        );
        let x = projected.normalize();
        let y = z.cross(x).normalize();
        let frame = Frame {
            origin_mm,
            x_axis: x.to_array(),
            y_axis: y.to_array(),
            z_axis: z.to_array(),
        };
        Ok(Self {
            exact: Axes::new(
                origin.map(|n| n.0),
                raw_x.map(|n| n.0),
                raw_norm.map(|n| n.0),
            )?,
            evidence: MeasuredFrame {
                frame,
                supplied_x_direction: xdir,
                supplied_normal: norm,
            },
        })
    }
    fn register(&self, p: &[Number]) -> Result<([SignedRoot; 2], f64)> {
        // Subtract the measured origin in decimal before rotating the short lever arms.
        let delta = std::array::from_fn(|i| &p[i].0 - &self.exact.origin[i]);
        let component = |i: usize| {
            delta[i]
                .to_f64()
                .context("Measured displacement exceeds numeric range")
        };
        let d = DVec3::new(component(0)?, component(1)?, component(2)?);
        let f = &self.evidence.frame;
        Ok((
            self.exact.project(&delta),
            d.dot(DVec3::from_array(f.z_axis)),
        ))
    }
}

fn position(
    t: Target,
    row: Option<&Row>,
    reg: Option<&Registration>,
    limit: f64,
) -> Result<Position> {
    let mut out = Position {
        target: t,
        status: "missing",
        limit_relation: None,
        observed_input_mm: None,
        registered_xy_mm: None,
        datum_height_mm: None,
        offset_xy_mm: None,
        radial_deviation_mm: None,
        diametrical_position_mm: None,
        diametrical_limit_mm: limit,
        margin_mm: None,
    };
    let Some(row) = row else { return Ok(out) };
    let raw = row.values();
    let n = if reg.is_some() { 3 } else { 2 };
    ensure!(
        n == 3 || raw[2].is_empty(),
        "Hole {} has a Z reading in setup_xy mode",
        out.target.hole
    );
    let cells = &raw[..n];
    let mut parsed = Vec::new();
    for s in cells.iter().filter(|s| !s.is_empty()) {
        parsed.push(
            number(s).with_context(|| format!("Invalid observation for {}", out.target.hole))?,
        )
    }
    if !parsed.is_empty() {
        out.observed_input_mm = Some(cells.iter().map(|s| s.to_string()).collect())
    }
    if parsed.len() != n {
        return Ok(out);
    }
    let xy = if let Some(r) = reg {
        let (xy, z) = r.register(&parsed)?;
        out.datum_height_mm = Some(z);
        xy
    } else {
        [
            SignedRoot::rational(&parsed[0].0),
            SignedRoot::rational(&parsed[1].0),
        ]
    };
    let nominal = out.target.nominal_xy_mm.map(decimal);
    let gap = [xy[0].offset(&nominal[0])?, xy[1].offset(&nominal[1])?];
    let radial = gap[0].hypot(gap[1]);
    let tol = decimal(limit);
    let relation = compare(&xy, &nominal, &tol);
    out.limit_relation = Some(match relation {
        Ordering::Less => "inside",
        Ordering::Equal => "on_limit",
        Ordering::Greater => "outside",
    });
    out.registered_xy_mm = Some([xy[0].value()?, xy[1].value()?]);
    out.offset_xy_mm = Some(gap);
    out.radial_deviation_mm = Some(radial);
    out.diametrical_position_mm = Some(2. * radial);
    out.margin_mm = Some(limit - 2. * radial);
    out.status = if relation != Ordering::Greater {
        "in_tolerance"
    } else {
        "out_of_tolerance"
    };
    Ok(out)
}

pub(super) fn evaluate(p: Plan, input: impl Read) -> Result<Report> {
    let mut csv = csv::Reader::from_reader(RecordedInput::new(input));
    let fields: BTreeSet<_> = [
        "record",
        "source_revision",
        "setup",
        "setup_number",
        "subject",
        "occurrence",
        "coordinates",
        "article",
        "inspector",
        "hole",
        "nominal_x_mm",
        "nominal_y_mm",
        "diametrical_limit_mm",
        "x",
        "y",
        "z",
    ]
    .into();
    let header = csv.headers()?;
    ensure!(
        header.len() == fields.len() && header.iter().collect::<BTreeSet<_>>() == fields,
        "Unexpected hole-position CSV headers"
    );
    let available: BTreeMap<_, _> = p.targets.iter().map(|h| (h.hole.as_str(), h)).collect();
    let mut general = BTreeMap::new();
    let mut values = BTreeMap::new();
    let mut mode = None;
    for (i, r) in csv.deserialize::<Row>().enumerate() {
        let r = r.with_context(|| format!("Invalid measurement CSV row {}", i + 2))?;
        ensure!(
            r.source_revision == p.source_revision,
            "Stale source revision on row {}: expected {}, found {}",
            i + 2,
            p.source_revision,
            r.source_revision
        );
        ensure!(
            r.setup == p.setup
                && r.setup_number == p.setup_number
                && r.subject == p.subject
                && r.occurrence == p.occurrence,
            "Setup identity or installed occurrence differs on row {}",
            i + 2
        );
        let m = match r.coordinates.as_str() {
            "setup_xy" => Coordinates::SetupXy,
            "measured_xyz" => Coordinates::MeasuredXyz,
            _ => anyhow::bail!("Unknown coordinate convention on row {}", i + 2),
        };
        ensure!(
            mode.is_none_or(|prev| prev == m),
            "Mixed coordinate conventions in observation file"
        );
        mode = Some(m);
        if r.record != "form" {
            ensure!(
                r.article.is_empty() && r.inspector.is_empty(),
                "Put article and inspector identity on the form row"
            )
        }
        if r.record == "hole" {
            let t = available
                .get(r.hole.as_str())
                .with_context(|| format!("Unknown or unselected hole {}", r.hole))?;
            ensure!(
                matches(&r.nominal_x_mm, t.nominal_xy_mm[0])
                    && matches(&r.nominal_y_mm, t.nominal_xy_mm[1])
                    && matches(&r.diametrical_limit_mm, p.diametrical_limit_mm),
                "Changed nominal or limit for {}",
                r.hole
            );
            let key = r.hole.clone();
            ensure!(
                values.insert(key.clone(), r).is_none(),
                "Duplicate hole reading {key}"
            );
        } else {
            ensure!(
                matches!(
                    r.record.as_str(),
                    "form"
                        | "setup_origin"
                        | "setup_x_direction"
                        | "setup_normal"
                        | "datum_origin"
                        | "datum_x_direction"
                        | "datum_normal"
                ),
                "Unknown hole-position record type {:?}",
                r.record
            );
            ensure!(
                [
                    &r.hole,
                    &r.nominal_x_mm,
                    &r.nominal_y_mm,
                    &r.diametrical_limit_mm
                ]
                .iter()
                .all(|v| v.is_empty()),
                "Unexpected hole fields on {} row",
                r.record
            );
            let key = r.record.clone();
            ensure!(
                general.insert(key.clone(), r).is_none(),
                "Duplicate frame or datum row {key}"
            );
        }
    }
    let mode = mode.context("Missing hole-position form identity")?;
    let head = general
        .remove("form")
        .context("Missing hole-position form identity")?;
    ensure!(
        head.values().iter().all(|s| s.is_empty()),
        "Unexpected readings in form identity row"
    );
    for (name, v) in axes(&p.setup_frame) {
        let key = format!("setup_{name}");
        let r = general
            .remove(&key)
            .with_context(|| format!("Missing issued {key} row"))?;
        ensure!(
            r.values().iter().zip(v).all(|(s, n)| {
                let issued = coordinate_text(n);
                number(s).is_ok_and(|x| Some(x.0) == crate::exact_decimal::parse_decimal(&issued))
            }),
            "Altered nominal setup frame row {key}"
        );
    }
    let reg = match mode {
        Coordinates::SetupXy => {
            ensure!(
                general.is_empty(),
                "Unexpected datum or record type in setup_xy mode"
            );
            None
        }
        Coordinates::MeasuredXyz => {
            let expected: BTreeSet<_> =
                ["datum_origin", "datum_normal", "datum_x_direction"].into();
            ensure!(
                general.keys().map(String::as_str).collect::<BTreeSet<_>>() == expected,
                "Missing or unexpected measured datum rows"
            );
            Some(Registration::new(&general)?)
        }
    };
    let mut holes = Vec::new();
    for t in p.targets {
        let row = values.get(&t.hole);
        holes.push(position(t, row, reg.as_ref(), p.diametrical_limit_mm)?)
    }
    let count = |status: &str| holes.iter().filter(|h| h.status == status).count();
    let inside = count("in_tolerance");
    let outside = count("out_of_tolerance");
    let missing = count("missing");
    Ok(Report {
        source_revision: p.source_revision,
        record_sha256: csv.into_inner().sha256(),
        setup: p.setup,
        setup_number: p.setup_number,
        subject: p.subject,
        occurrence: p.occurrence,
        part: p.part,
        coordinates: mode,
        setup_frame: p.setup_frame,
        measured_frame: reg.map(|r| r.evidence),
        article: head.article,
        inspector: head.inspector,
        in_tolerance: inside,
        out_of_tolerance: outside,
        missing,
        passed: missing == 0 && outside == 0,
        holes,
    })
}
