//! Measured hole coordinates from the actual oriented material face and its adjoining walls.
mod audit;
mod topology;
pub(crate) use audit::audit_csv;
pub(crate) use topology::thread_geometry;
const THREAD_COLUMNS: [&str; 9] = [
    "thread_id",
    "designation",
    "nominal_diameter_mm",
    "pitch_mm",
    "hand",
    "tolerance_class",
    "full_thread_start_mm",
    "full_thread_length_mm",
    "modeled_thread_diameter_mm",
];
pub(super) const COLUMNS: [&str; 37] = [
    "record",
    "setup",
    "number",
    "subject",
    "occurrence",
    "units",
    "depth_direction",
    "origin_x_mm",
    "origin_y_mm",
    "origin_z_mm",
    "x_axis_x",
    "x_axis_y",
    "x_axis_z",
    "y_axis_x",
    "y_axis_y",
    "y_axis_z",
    "z_axis_x",
    "z_axis_y",
    "z_axis_z",
    "hole",
    "x_mm",
    "y_mm",
    "axis_x",
    "axis_y",
    "axis_z",
    "entry_diameter_mm",
    "entry",
    "termination",
    "depth_mm",
    "stage",
    "geometry",
    "from_mm",
    "to_mm",
    "start_diameter_mm",
    "end_diameter_mm",
    "included_angle_deg",
    "reason",
];
use crate::{
    inspection, parts,
    project::{self, Model, Project},
};
use anyhow::{Context, Result, ensure};
use cadrum::DVec3;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::Write;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Definition {
    id: String,
    #[serde(rename = "ref")]
    subject: String,
    occurrence: Option<String>,
    #[serde(rename = "number")]
    _number: Option<String>,
    title: Option<String>,
    face_point: [Value; 3],
    origin: [Value; 3],
    outward: [Value; 3],
    x_direction: [Value; 3],
    position_inspection: Option<crate::hole_position::Pattern>,
}

#[derive(Clone, Serialize)]
pub struct Frame {
    pub origin_mm: [f64; 3],
    pub x_axis: [f64; 3],
    pub y_axis: [f64; 3],
    pub z_axis: [f64; 3],
}
impl Frame {
    fn z(&self) -> DVec3 {
        DVec3::from_array(self.z_axis)
    }
    fn xy(&self, p: DVec3) -> [f64; 2] {
        let d = p - DVec3::from_array(self.origin_mm);
        [
            d.dot(DVec3::from_array(self.x_axis)),
            d.dot(DVec3::from_array(self.y_axis)),
        ]
    }
}
#[derive(Clone, Serialize)]
pub struct Stage {
    pub geometry: &'static str,
    pub from_mm: f64,
    pub to_mm: f64,
    pub start_diameter_mm: f64,
    pub end_diameter_mm: f64,
    pub included_angle_deg: Option<f64>,
}
#[derive(Clone, Serialize)]
pub struct Hole {
    pub label: String,
    pub xy_mm: [f64; 2],
    pub center_world_mm: [f64; 3],
    pub axis_world: Option<[f64; 3]>,
    pub entry_diameter_mm: f64,
    pub entry: &'static str,
    pub termination: &'static str,
    pub depth_mm: Option<f64>,
    pub stages: Vec<Stage>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub threads: Vec<crate::threads::Thread>,
    pub reason: Option<String>,
}
impl Hole {
    fn at(p: &DVec3, radius: f64, f: &Frame) -> Self {
        Self {
            label: String::new(),
            xy_mm: f.xy(*p),
            center_world_mm: p.to_array(),
            axis_world: None,
            entry_diameter_mm: 2. * radius,
            entry: "unclassified",
            termination: "unknown",
            depth_mm: None,
            stages: Vec::new(),
            threads: Vec::new(),
            reason: None,
        }
    }
    fn finish(&mut self, end: &'static str, depth: f64) {
        self.depth_mm = Some(depth);
        self.termination = end;
    }
    fn classify_entry(&mut self) {
        self.entry = match self.stages.as_slice() {
            [s, second, ..]
                if s.geometry == "cone"
                    && second.geometry == "cylinder"
                    && s.start_diameter_mm > s.end_diameter_mm =>
            {
                "countersink"
            }
            [a, b, ..]
                if a.geometry == "cylinder" && b.start_diameter_mm < a.start_diameter_mm - 1e-5 =>
            {
                "counterbore"
            }
            [a, ..] if a.geometry == "cone" => "conical",
            [a, ..] if a.geometry == "cylinder" => "cylindrical",
            _ => self.entry,
        };
    }
}
#[derive(Clone, Serialize)]
pub struct Opening {
    pub classification: &'static str,
    pub xy_mm: Option<[f64; 2]>,
    pub diameter_mm: Option<f64>,
    pub reason: String,
}

#[derive(Serialize)]
pub struct Map {
    pub id: String,
    pub number: String,
    pub title: String,
    pub subject: String,
    pub occurrence: String,
    pub part: String,
    pub units: &'static str,
    pub depth_direction: &'static str,
    pub frame: Frame,
    pub holes: Vec<Hole>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position_inspection: Option<crate::hole_position::Pattern>,
    pub other_openings: Vec<Opening>,
    /// Machine XY outlines of all wires in the selected, trimmed material face.
    pub face_loops_mm: Vec<Vec<[f64; 2]>>,
}

fn vec3(spec: &[Value; 3], params: &Value) -> Result<DVec3> {
    Ok(DVec3::new(
        parts::geometric_value(&spec[0], params)?,
        parts::geometric_value(&spec[1], params)?,
        parts::geometric_value(&spec[2], params)?,
    ))
}

pub fn definition<'a>(p: &'a Project, id: &str) -> Result<&'a Value> {
    p.hole_setups
        .iter()
        .find(|s| s["id"] == id)
        .with_context(|| format!("Unknown hole setup {id:?}"))
}
pub fn number(spec: &Value) -> Result<&str> {
    match spec.get("number") {
        None => project::id(spec),
        Some(v) => v
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .context("A setup number must be nonempty text"),
    }
}
pub fn measure(model: &Model, spec: &Value) -> Result<Map> {
    project::id(spec)?;
    let sheet_number = number(spec)?.to_owned();
    let subject = spec["ref"]
        .as_str()
        .context("Hole setup requires a subject ref")?;
    let params = model.parameters(subject)?;
    let d: Definition = serde_json::from_value(crate::parameters::substitute(spec, params)?)?;
    ensure!(
        d.occurrence.is_some() || model.leaves(&d.subject).is_err(),
        "An assembly hole setup requires an explicit leaf occurrence"
    );
    let path = d.occurrence.as_deref().unwrap_or(&d.subject);
    let (part, shape) = inspection::occurrence(model, &d.subject, path)?;
    let [solid] = shape.0.as_slice() else {
        anyhow::bail!("Select one solid occurrence for a machining setup")
    };
    let origin = vec3(&d.origin, params)?;
    let witness = vec3(&d.face_point, params)?;
    let normal = vec3(&d.outward, params)?
        .try_normalize()
        .context("Invalid outward direction")?;
    let x = vec3(&d.x_direction, params)?
        .try_normalize()
        .context("Invalid X direction")?;
    let topo = topology::Topology::load(solid, witness, normal)?;
    let (plane, z) = topo.plane();
    ensure!(
        (origin - plane).dot(z).abs() <= 1e-6,
        "Machine zero must lie in the selected face plane"
    );
    ensure!(
        x.dot(z).abs() <= 1e-7,
        "Machine X direction must lie in the selected face plane"
    );
    let y = z.cross(x).normalize();
    let x = y.cross(z).normalize();
    let frame = Frame {
        origin_mm: origin.to_array(),
        x_axis: x.to_array(),
        y_axis: y.to_array(),
        z_axis: z.to_array(),
    };
    let (mut holes, other_openings, face_loops_mm) = topo.openings(&frame);
    for thread in crate::threads::located(model, &d.subject, path)? {
        if thread.kind == crate::threads::Kind::Internal
            && let Some(h) = holes.iter_mut().find(|h| {
                DVec3::from_array(h.center_world_mm).distance(DVec3::from_array(thread.origin_mm))
                    <= 1e-5
                    && h.axis_world.is_some_and(|a| {
                        DVec3::from_array(a).distance(DVec3::from_array(thread.axis)) <= 1e-7
                    })
            })
        {
            h.threads.push(thread);
        }
    }
    if let Some(pattern) = &d.position_inspection {
        pattern.validate(&holes)?;
    }
    Ok(Map {
        id: d.id.clone(),
        number: sheet_number,
        title: d.title.unwrap_or_else(|| "Hole coordinate setup".into()),
        subject: d.subject.clone(),
        occurrence: path.into(),
        part: part.into(),
        units: "mm",
        depth_direction: "into part along -Z",
        frame,
        holes,
        other_openings,
        face_loops_mm,
        position_inspection: d.position_inspection,
    })
}

pub(crate) fn coordinate_text(n: f64) -> String {
    if n.abs() < 0.5e-9 {
        "0".into()
    } else {
        format!("{n:.9}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    }
}

impl Map {
    pub fn write_csv(&self, out: impl Write) -> Result<()> {
        let mut csv = csv::Writer::from_writer(out);
        let mut header = COLUMNS.to_vec();
        if self.holes.iter().any(|h| !h.threads.is_empty()) {
            header.extend(THREAD_COLUMNS);
        }
        csv.write_record(&header)?;
        let mut base = vec![String::new(); header.len()];
        for (dst, src) in base[0..7].iter_mut().zip([
            "datum",
            &self.id,
            &self.number,
            &self.subject,
            &self.occurrence,
            self.units,
            self.depth_direction,
        ]) {
            *dst = src.into();
        }
        let numeric = coordinate_text;
        for (dest, n) in base[7..19].iter_mut().zip(
            [
                self.frame.origin_mm,
                self.frame.x_axis,
                self.frame.y_axis,
                self.frame.z_axis,
            ]
            .into_iter()
            .flatten(),
        ) {
            *dest = numeric(n);
        }
        csv.write_record(&base)?;
        for h in &self.holes {
            let mut row = base.clone();
            row[0] = "hole".into();
            row[19] = h.label.clone();
            for (d, v) in row[20..25].iter_mut().zip(
                h.xy_mm
                    .into_iter()
                    .chain(h.axis_world.into_iter().flatten()),
            ) {
                *d = numeric(v);
            }
            row[25] = numeric(h.entry_diameter_mm);
            row[26] = h.entry.into();
            row[27] = h.termination.into();
            row[28] = h.depth_mm.map(numeric).unwrap_or_default();
            row[36] = h.reason.clone().unwrap_or_default();
            if h.stages.is_empty() {
                csv.write_record(&row)?;
            }
            for (i, s) in h.stages.iter().enumerate() {
                row[29] = (i + 1).to_string();
                row[30] = s.geometry.into();
                for (d, v) in row[31..35].iter_mut().zip([
                    s.from_mm,
                    s.to_mm,
                    s.start_diameter_mm,
                    s.end_diameter_mm,
                ]) {
                    *d = numeric(v);
                }
                row[35] = s.included_angle_deg.map(numeric).unwrap_or_default();
                csv.write_record(&row)?;
            }
            for thread in &h.threads {
                row[0] = "thread".into();
                row[29..37].fill(String::new());
                let columns = [
                    thread.id.clone(),
                    thread.designation.clone(),
                    numeric(thread.nominal_diameter_mm),
                    numeric(thread.pitch_mm),
                    thread.hand.as_str().into(),
                    thread.class.clone(),
                    numeric(thread.full_thread_start_mm),
                    numeric(thread.full_thread_length_mm),
                    numeric(thread.geometry.modeled_diameter_mm),
                ];
                row[37..].clone_from_slice(&columns);
                csv.write_record(&row)?;
            }
        }
        for other in &self.other_openings {
            let mut row = base.clone();
            row[0] = other.classification.into();
            if let Some([x, y]) = other.xy_mm {
                row[20] = numeric(x);
                row[21] = numeric(y);
            }
            row[25] = other.diameter_mm.map(numeric).unwrap_or_default();
            row[36] = other.reason.clone();
            csv.write_record(&row)?;
        }
        csv.flush()?;
        Ok(())
    }
    pub fn pdf(&self) -> Result<Vec<u8>> {
        crate::drawings::hole_setup_pdf(self).map_err(anyhow::Error::msg)
    }
}
