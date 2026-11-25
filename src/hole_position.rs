//! Planar position of supplied hole-center observations in an issued machine datum.
mod csv_record;
mod plot;
mod registration;
use crate::{
    hole_map::{self, Frame, Hole, Map, coordinate_text},
    project::{Model, Project},
};
use anyhow::{Context, Result, ensure};
use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Pattern {
    pub diametrical_limit_mm: f64,
    pub holes: Vec<String>,
}
impl Pattern {
    pub(crate) fn validate(&self, holes: &[Hole]) -> Result<()> {
        ensure!(
            crate::parts::geometric_number(self.diametrical_limit_mm)? > 0.,
            "Hole-position diametrical limit must be positive"
        );
        ensure!(
            !self.holes.is_empty(),
            "Declare at least one hole in position_inspection.holes"
        );
        let mut seen = BTreeSet::new();
        for id in &self.holes {
            ensure!(seen.insert(id), "Duplicate hole {id:?} in position pattern");
            let h = holes
                .iter()
                .find(|h| h.label == *id)
                .with_context(|| format!("Unknown hole {id:?} in position pattern"))?;
            ensure!(
                h.reason.is_none()
                    && h.axis_world.is_some()
                    && h.stages.iter().any(|s| s.geometry == "cylinder"),
                "Hole {id} has no completely recognized coaxial cylindrical bore in this setup"
            );
        }
        Ok(())
    }
}

#[derive(Copy, Clone, Default, ValueEnum, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Coordinates {
    #[default]
    SetupXy,
    MeasuredXyz,
}
impl Coordinates {
    fn name(self) -> &'static str {
        match self {
            Self::SetupXy => "setup_xy",
            Self::MeasuredXyz => "measured_xyz",
        }
    }
}
pub struct Options {
    pub template: Option<PathBuf>,
    pub readings: Option<PathBuf>,
    pub coordinates: Option<Coordinates>,
    pub plot: Option<PathBuf>,
}

#[derive(Serialize)]
pub(super) struct Target {
    pub hole: String,
    pub entry: &'static str,
    pub nominal_xy_mm: [f64; 2],
    pub native_center_world_mm: [f64; 3],
    pub native_axis_world: [f64; 3],
}
#[derive(Serialize)]
struct Plan {
    source_revision: String,
    setup: String,
    setup_number: String,
    subject: String,
    occurrence: String,
    part: String,
    setup_frame: Frame,
    diametrical_limit_mm: f64,
    targets: Vec<Target>,
}
impl Plan {
    fn new(map: Map, revision: &str) -> Result<Self> {
        let config = map.position_inspection.context(
            "This hole setup has no position_inspection pattern or numerical diametrical limit",
        )?;
        let mut targets = Vec::new();
        for id in config.holes {
            let h = map
                .holes
                .iter()
                .find(|h| h.label == id)
                .context("Missing configured hole")?;
            targets.push(Target {
                hole: id,
                entry: h.entry,
                nominal_xy_mm: h
                    .xy_mm
                    .map(|n| coordinate_text(n).parse().expect("finite setup coordinate")),
                native_center_world_mm: h.center_world_mm,
                native_axis_world: h.axis_world.context("Missing bore axis")?,
            });
        }
        Ok(Self {
            source_revision: revision.into(),
            setup: map.id,
            setup_number: map.number,
            subject: map.subject,
            occurrence: map.occurrence,
            part: map.part,
            setup_frame: map.frame,
            diametrical_limit_mm: config.diametrical_limit_mm,
            targets,
        })
    }
}

#[derive(Serialize)]
struct Position {
    #[serde(flatten)]
    target: Target,
    status: &'static str,
    limit_relation: Option<&'static str>,
    observed_input_mm: Option<Vec<String>>,
    registered_xy_mm: Option<[f64; 2]>,
    datum_height_mm: Option<f64>,
    offset_xy_mm: Option<[f64; 2]>,
    radial_deviation_mm: Option<f64>,
    diametrical_position_mm: Option<f64>,
    diametrical_limit_mm: f64,
    margin_mm: Option<f64>,
}
#[derive(Serialize)]
struct Report {
    source_revision: String,
    record_sha256: String,
    setup: String,
    setup_number: String,
    subject: String,
    occurrence: String,
    part: String,
    coordinates: Coordinates,
    setup_frame: Frame,
    measured_frame: Option<csv_record::MeasuredFrame>,
    article: String,
    inspector: String,
    in_tolerance: usize,
    out_of_tolerance: usize,
    missing: usize,
    passed: bool,
    holes: Vec<Position>,
}

fn new_file(path: &Path, ext: &str, bytes: &[u8]) -> Result<()> {
    ensure!(
        path.extension()
            .and_then(|x| x.to_str())
            .is_some_and(|x| x.eq_ignore_ascii_case(ext)),
        "Use a .{ext} output"
    );
    let parent = path
        .parent()
        .filter(|s| !s.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(bytes)?;
    file.persist_noclobber(path)
        .with_context(|| format!("Choose a new output file: {}", path.display()))?;
    Ok(())
}
pub fn run(p: &Project, m: &Model, setup: &str, revision: &str, options: Options) -> Result<Value> {
    let map = hole_map::measure(m, hole_map::definition(p, setup)?)?;
    let plan = Plan::new(map, revision)?;
    if let Some(path) = options.readings {
        let record =
            fs::File::open(&path).with_context(|| format!("Reading {}", path.display()))?;
        let result = csv_record::evaluate(plan, record)?;
        if let Some(path) = options.plot.as_ref() {
            new_file(path, "svg", plot::chart(&result).as_bytes())?
        }
        let mut data = serde_json::to_value(result)?;
        if let Some(path) = options.plot {
            data["plot"] = json!(path)
        }
        Ok(data)
    } else {
        let mut data = serde_json::to_value(&plan)?;
        if let Some(path) = options.template {
            let coord = options.coordinates.unwrap_or_default();
            new_file(&path, "csv", &csv_record::template(&plan, coord)?)?;
            data["template"] = json!(path);
            data["coordinates"] = json!(coord);
        }
        Ok(data)
    }
}
