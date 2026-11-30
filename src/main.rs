use anyhow::{Context, Result, bail, ensure};
use cadex::{
    drawings,
    kernel::Shape,
    project::{self, Model, Project},
};
use clap::{Parser, Subcommand};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};
use tempfile::{Builder, NamedTempFile};
mod bundled;
mod family_cli;
mod motion_export_cli;

#[derive(Parser)]
#[command(
    version,
    about = "Agent-native parametric mechanical CAD. Commands return JSON."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(clap::Args)]
struct SectionOptions {
    /// Cut the displayed model at a world coordinate, for example Y=-9.
    #[arg(long, value_name = "AXIS=MM")]
    section: Option<cadex::section::PrincipalCut>,
    /// Keep the side with higher coordinates.
    #[arg(long, requires = "section")]
    keep_higher: bool,
}
impl SectionOptions {
    fn cut(&self) -> Option<cadex::section::PrincipalCut> {
        self.section
            .map(|plane| plane.keep_higher(self.keep_higher))
    }
}

#[derive(Subcommand)]
enum Command {
    /// Create an empty millimetre-based project.
    Init { project: PathBuf },
    /// Open a live, interactive 3D view. With no object, show the largest root assembly.
    View {
        project: PathBuf,
        object: Option<String>,
        #[arg(long, default_value_t = 0)]
        port: u16,
        /// Print the local URL without opening a browser.
        #[arg(long)]
        no_open: bool,
        #[command(flatten)]
        section: SectionOptions,
    },
    /// Render an orthographic 3D view to PNG in the native Rust process.
    Capture {
        project: PathBuf,
        object: String,
        output: PathBuf,
        #[arg(long, value_enum, default_value = "iso")]
        view: cadex::capture::View,
        #[arg(long, value_enum, default_value = "shaded")]
        mode: cadex::capture::Mode,
        #[arg(long, default_value_t = 1024)]
        width: u32,
        #[arg(long, default_value_t = 768)]
        height: u32,
        /// Show only this occurrence path or subassembly.
        #[arg(long)]
        occurrence: Option<String>,
        /// Use displacements and item balloons from this assembly drawing.
        #[arg(long)]
        explode: Option<String>,
        /// Installed subassembly path of the drawing subject.
        #[arg(long, requires = "explode")]
        scope: Option<String>,
        /// Percentage of the published displacements (default 100).
        #[arg(long, requires = "explode")]
        separation: Option<f64>,
        #[command(flatten)]
        section: SectionOptions,
    },
    /// Review a live model in the browser; read the latest picked occurrence at /selection.
    Watch {
        project: PathBuf,
        object: String,
        #[arg(long, default_value_t = 7879)]
        port: u16,
    },
    /// Read the parametric definitions and source revision.
    Inspect { project: PathBuf },
    /// Compare two project files or saved revision files without changing either.
    Compare {
        before: PathBuf,
        after: PathBuf,
        /// Limit geometry, placements and drawings to this definition and its dependencies.
        #[arg(long)]
        object: Option<String>,
    },
    /// Compare the occupied material of a part or one installed leaf between two revisions.
    CompareMaterial {
        before: PathBuf,
        after: PathBuf,
        object: String,
        /// New directory for the offline 3D comparison, STEP regions and volume report.
        output: PathBuf,
        /// Compare a leaf in the selected assembly's coordinate system.
        #[arg(long)]
        occurrence: Option<String>,
    },
    /// Sample both trimmed boundaries and measure the nearest surface in the other revision.
    SurfaceDeviation {
        before: PathBuf,
        after: PathBuf,
        object: String,
        #[arg(long)]
        occurrence: Option<String>,
        /// Number of interior UV cells along each face direction.
        #[arg(long, default_value_t = 5)]
        face_grid: u16,
        /// Number of parameter intervals along each topological edge.
        #[arg(long, default_value_t = 16)]
        edge_intervals: u16,
    },
    /// Trace material, gaps and overlaps along a world-space segment through two installed solids.
    MaterialLine {
        project: PathBuf,
        assembly: String,
        first: String,
        second: String,
        #[arg(long, num_args = 3, allow_hyphen_values = true, required = true)]
        from: Vec<f64>,
        #[arg(long, num_args = 3, allow_hyphen_values = true, required = true)]
        to: Vec<f64>,
    },
    /// Inspect feature, definition, and occurrence dependencies.
    Tree {
        project: PathBuf,
        id: Option<String>,
    },
    /// List supported authoring operations and executable JSON examples.
    Catalog,
    /// List revisions saved before successful edits.
    History { project: PathBuf },
    /// Verify and restore a previous revision using its SHA-256.
    Restore {
        project: PathBuf,
        snapshot: String,
        #[arg(long)]
        preview: bool,
        #[arg(long)]
        revision: Option<String>,
    },
    /// Read analytic measurements from an independent STEP file.
    InspectStep { file: PathBuf },
    /// Diagnose imported solids and report measured edge-on-face errors.
    DiagnoseStep { file: PathBuf },
    /// Write the source, checked STEP copy and evidence into a new directory.
    RepairStep {
        file: PathBuf,
        output: PathBuf,
        #[arg(long)]
        max_deviation_mm: f64,
    },
    /// Embed purchased or legacy STEP solids into an editable project.
    ImportStep {
        project: PathBuf,
        id: String,
        file: PathBuf,
        /// Opt into bounded correction and embed both original and checked assets.
        #[arg(long)]
        repair_within_mm: Option<f64>,
    },
    /// Solve a JSON sketch and report degrees of freedom and residuals.
    SolveSketch { file: PathBuf },
    /// Return a complete starter project JSON document.
    Example {
        #[arg(value_parser=bundled::names(bundled::EXAMPLES))]
        name: String,
        /// Save a new editable file with the exact example bytes and report its revision.
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Read bundled authoring documentation.
    Guide {
        #[arg(default_value="overview",value_parser=bundled::names(bundled::GUIDES))]
        topic: String,
    },
    /// List explicitly declared threads measured on the solid and located in the selected object.
    Threads {
        project: PathBuf,
        object: String,
        #[arg(long)]
        occurrence: Option<String>,
    },
    /// Inspect the planar center position of a declared hole pattern in a machining setup.
    HolePosition {
        project: PathBuf,
        setup: String,
        /// Write a new blank measurement CSV.
        #[arg(long, conflicts_with = "readings")]
        template: Option<PathBuf>,
        /// Read a filled, revision-bound measurement CSV.
        #[arg(long)]
        readings: Option<PathBuf>,
        /// Input registration convention for the blank template (default setup-xy).
        #[arg(long, value_enum, requires = "template")]
        coordinates: Option<cadex::hole_position::Coordinates>,
        /// Write a new SVG deviation chart for this record.
        #[arg(long, requires = "readings")]
        plot: Option<PathBuf>,
    },
    /// Measure a saved datum-based hole setup and optionally export its coordinate table and setup sheet.
    HoleMap {
        project: PathBuf,
        setup: String,
        #[arg(long)]
        csv: Option<PathBuf>,
        #[arg(long)]
        pdf: Option<PathBuf>,
    },
    /// Measure a developed sheet-metal blank and optionally export its flat DXF.
    Flat {
        project: PathBuf,
        part: String,
        feature: String,
        #[arg(long)]
        dxf: Option<PathBuf>,
    },
    /// Export the boundary and holes of one selected planar face at 1:1 in millimetres.
    Profile {
        project: PathBuf,
        object: String,
        output: PathBuf,
        #[arg(long, num_args = 3, allow_hyphen_values = true, required = true)]
        point: Vec<f64>,
        #[arg(long, num_args = 3, allow_hyphen_values = true)]
        normal: Option<Vec<f64>>,
        #[arg(long, num_args = 3, allow_hyphen_values = true)]
        x_axis: Option<Vec<f64>>,
        #[arg(long, default_value_t = 0.01)]
        chord_tolerance: f64,
    },
    /// Measure the union of solid interiors cut by a world plane, optionally writing a 1:1 DXF.
    Section {
        project: PathBuf,
        object: String,
        #[arg(long, num_args = 3, allow_hyphen_values = true, required = true)]
        point: Vec<f64>,
        #[arg(long, num_args = 3, allow_hyphen_values = true, required = true)]
        normal: Vec<f64>,
        #[arg(long, num_args = 3, allow_hyphen_values = true)]
        x_axis: Option<Vec<f64>>,
        #[arg(long, default_value_t = 0.01)]
        chord_tolerance: f64,
        #[arg(long)]
        dxf: Option<PathBuf>,
    },
    /// Probe material at a point, in project millimetres.
    Probe {
        project: PathBuf,
        object: String,
        #[arg(allow_hyphen_values = true)]
        x: f64,
        #[arg(allow_hyphen_values = true)]
        y: f64,
        #[arg(allow_hyphen_values = true)]
        z: f64,
    },
    /// Resolve a picked world point to trimmed B-rep faces and their analytic surfaces.
    Surface {
        project: PathBuf,
        object: String,
        #[arg(allow_hyphen_values = true)]
        x: f64,
        #[arg(allow_hyphen_values = true)]
        y: f64,
        #[arg(allow_hyphen_values = true)]
        z: f64,
        #[arg(long)]
        occurrence: Option<String>,
        #[arg(long, default_value_t = 0.03)]
        tolerance: f64,
    },
    /// Sweep an assembly parameter over a discrete set of poses and measure collisions.
    Sweep {
        project: PathBuf,
        assembly: String,
        parameter: String,
        #[arg(long, allow_hyphen_values = true)]
        start: f64,
        #[arg(long, allow_hyphen_values = true)]
        end: f64,
        #[arg(long)]
        steps: usize,
    },
    /// Apply a JSON command batch, or pass - to read stdin.
    Apply {
        project: PathBuf,
        commands: String,
        #[arg(long)]
        preview: bool,
        #[arg(long)]
        revision: Option<String>,
    },
    /// Issue a blank first-article PDF, drawing and matching measurement CSV in a new directory.
    InspectionForm {
        project: PathBuf,
        drawing: String,
        output: PathBuf,
    },
    /// Compare supplied first-article readings against the issued drawing and exact source revision.
    InspectionReport {
        project: PathBuf,
        drawing: String,
        readings: PathBuf,
    },
    /// Rebuild geometry, verify checks, and lay out every drawing.
    Validate { project: PathBuf },
    /// Inspect one named check, including witnesses for failed or indeterminate results.
    CheckReport { project: PathBuf, id: String },
    /// Inspect a resolved mating frame, including part-local and installed ray witnesses.
    DatumReport {
        project: PathBuf,
        object: String,
        name: String,
        #[arg(long)]
        occurrence: Option<String>,
    },
    /// Return dimensions, volume and cylindrical face locations.
    Measure { project: PathBuf, object: String },
    /// Compute mass, centre of mass and inertia from material density and actual solid geometry.
    Mass { project: PathBuf, object: String },
    /// Generate a model-derived structural member cut list.
    CutList { project: PathBuf, assembly: String },
    /// Report nominal developed cut lengths, tangent runs and signed bend-plane rotations.
    BendSchedule {
        project: PathBuf,
        object: String,
        #[arg(long)]
        csv: Option<PathBuf>,
    },
    /// Measure minimum distance and overlap between two named leaf occurrences.
    Clearance {
        project: PathBuf,
        assembly: String,
        first: String,
        second: String,
    },
    /// Count orderable components or inspect the individual physical leaves.
    Bom {
        project: PathBuf,
        object: String,
        /// Count every geometric part occurrence inside supplier assemblies.
        #[arg(long)]
        physical: bool,
    },
    /// Inspect cylinder axes. Each pick point uses its leaf's part-local XYZ coordinates in mm.
    Axes {
        project: PathBuf,
        object: String,
        first: String,
        second: String,
        #[arg(long, num_args = 3, allow_hyphen_values = true, required = true)]
        first_point: Vec<f64>,
        #[arg(long, num_args = 3, allow_hyphen_values = true, required = true)]
        second_point: Vec<f64>,
        #[arg(long, default_value_t = cadex::axes::DEFAULT_PICK_MM)]
        pick_tolerance: f64,
    },
    /// Compute actual overlapping volumes in an assembly.
    Interference { project: PathBuf, assembly: String },
    /// Write an object (.step, .glb, .stl, .html) or drawing (.pdf, .svg).
    Export {
        project: PathBuf,
        id: String,
        output: PathBuf,
    },
    /// Export a mechanism and its geometry for a native motion interoperability test.
    ExportMotion {
        project: PathBuf,
        assembly: String,
        /// New directory for the STEP and any required companion files.
        directory: PathBuf,
        #[arg(long, value_enum)]
        target: motion_export_cli::Target,
    },
    /// Write an ordered vector PDF book from the project's factory drawings.
    DrawingBook {
        project: PathBuf,
        output: PathBuf,
        /// Repeat to select drawing IDs in print order. Defaults to project order.
        #[arg(long = "sheet", value_name = "ID")]
        sheets: Vec<String>,
        /// Append all declared machining setup charts, including their continuation pages.
        #[arg(long)]
        include_setups: bool,
    },
    /// Export verified STEP files, drawings, BOMs and source to a new directory.
    Package { project: PathBuf, output: PathBuf },
    /// List named configurations and their resolved parameters. Optionally rebuild every variant.
    Configurations {
        project: PathBuf,
        #[arg(long)]
        validate: bool,
    },
    /// Compare installed geometry, BOM and drawings between two named configurations.
    CompareConfigurations {
        project: PathBuf,
        before: String,
        after: String,
        #[arg(long)]
        object: Option<String>,
    },
    /// Materialize and validate one configuration as an independent editable project.
    Configure {
        project: PathBuf,
        name: String,
        output: PathBuf,
        #[arg(long)]
        expect: Option<String>,
    },
    /// Issue every named configuration and its matching fabrication package as one family.
    PackageFamily {
        project: PathBuf,
        output: PathBuf,
        #[arg(long)]
        expect: Option<String>,
        #[arg(long)]
        manufacturing: bool,
    },
    /// Check the family master, each configured project and each fabrication manifest.
    VerifyFamily {
        directory: PathBuf,
        #[arg(long)]
        manufacturing: bool,
    },
    /// Check a package's source revision, inventory and file hashes.
    VerifyPackage {
        directory: PathBuf,
        /// Also check installed fabricated parts, purchasing quantities, flat patterns and tube cuts.
        #[arg(long)]
        manufacturing: bool,
    },
}
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn triple(values: Vec<f64>) -> Result<[f64; 3]> {
    values
        .try_into()
        .map_err(|_| anyhow::anyhow!("Expected three coordinates"))
}
fn parent(p: &Path) -> &Path {
    p.parent()
        .filter(|v| !v.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}
fn read(p: &Path) -> Result<(Project, Vec<u8>)> {
    let bytes = fs::read(p).with_context(|| format!("Reading {}", p.display()))?;
    let project =
        cadex::json_io::project(&bytes).with_context(|| format!("Parsing {}", p.display()))?;
    Ok((project, bytes))
}
fn save(p: &Path, doc: &Project, expected: Option<&str>) -> Result<String> {
    save_bytes(p, &cadex::json_io::project_bytes(doc)?, expected)
}
fn save_bytes(p: &Path, bytes: &[u8], expected: Option<&str>) -> Result<String> {
    fs::create_dir_all(parent(p))?;
    // Edits through a symbolic link update the linked design and share its
    // lock with writers addressing the target directly.
    let target = expected.map(|_| p.canonicalize()).transpose()?;
    let p = target.as_deref().unwrap_or(p);
    let lock_path = p.with_added_extension("cadex-lock");
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(lock_path)?;
    fs2::FileExt::lock_exclusive(&lock)?;
    let mut temp = NamedTempFile::new_in(parent(p))?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    match expected {
        Some(rev) => {
            let previous = fs::read(p)?;
            ensure!(
                hash(&previous) == rev,
                "Project changed on disk. Inspect and retry."
            );
            if previous == bytes {
                return Ok(rev.to_owned());
            }
            cadex::history::remember(p, rev, &previous)?;
            temp.persist(p)?;
        }
        None => {
            temp.persist_noclobber(p)
                .context("Cannot create project without replacing an existing file")?;
        }
    }
    Ok(hash(bytes))
}
fn drawing<'a>(p: &'a Project, id: &str) -> Result<&'a Value> {
    p.drawings
        .iter()
        .find(|s| s["id"] == id)
        .with_context(|| format!("Unknown drawing {id}"))
}
fn sheet(p: &Project, m: &Model, id: &str) -> Result<drawings::PreparedSheet> {
    drawings::project_sheet(p, m, drawing(p, id)?)
}
fn validate(p: &Project, m: &Model) -> Result<Value> {
    let checks = m.checks(p)?;
    for d in &p.drawings {
        let id = project::id(d)?;
        sheet(p, m, id)?
            .validate_formats()
            .map_err(anyhow::Error::msg)
            .with_context(|| format!("Drawing {id}"))?;
    }
    for setup in &p.hole_setups {
        cadex::hole_map::measure(m, setup)?
            .pdf()
            .with_context(|| format!("Invalid hole setup {}", setup["id"]))?;
    }
    let mut result = json!({"objects":m.ids(),"checks":checks,"drawings":p.drawings.len()});
    if !p.hole_setups.is_empty() {
        result["hole_setups"] = json!(p.hole_setups.len());
    }
    Ok(result)
}
fn step(model: &Model, id: &str, path: &Path) -> Result<()> {
    cadex::step::write(model, id, File::create(path)?)?;
    let reread = Shape(cadex::step::read_solids(&fs::read(path)?)?);
    cadex::step::verify_roundtrip(model, id, &reread)
}
fn export(p: &Project, m: &Model, id: &str, path: &Path) -> Result<()> {
    let ext = path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "pdf" | "svg" | "dxf" => sheet(p, m, id)?.write(path).map_err(anyhow::Error::msg),
        "stp" | "step" => step(m, id, path),
        "glb" => Ok(m
            .shape(id)?
            .mesh()
            .map_err(anyhow::Error::msg)?
            .write_gltf_binary(&mut File::create(path)?)?),
        "stl" => Ok(m
            .shape(id)?
            .mesh()
            .map_err(anyhow::Error::msg)?
            .write_stl(&mut File::create(path)?)?),
        "html" => cadex::viewer::write_project(p, m, id, path),
        _ => bail!("Unsupported output extension {ext:?}"),
    }
}
fn package(
    p: &Project,
    m: &Model,
    revision: &str,
    source_bytes: &[u8],
    out: &Path,
) -> Result<Value> {
    ensure!(!out.try_exists()?, "Choose a new package directory");
    let vendor_internals = cadex::design_tree::vendor_internal_definitions(p, m)?;
    let all_parts_purchased = p.parts.iter().all(|part| {
        part["id"]
            .as_str()
            .is_some_and(|id| m.purchases().contains_key(id) || vendor_internals.contains(id))
    });
    ensure!(
        !p.parts.is_empty() && (!p.drawings.is_empty() || all_parts_purchased),
        "A package requires parts and drawings unless every part is purchased or included in a purchased assembly"
    );
    let validation = json!({"objects":m.ids(),"checks":m.checks(p)?,"drawings":p.drawings.len()});
    fs::create_dir_all(parent(out))?;
    let staging = tempfile::tempdir_in(parent(out))?;
    let dir = staging.path();
    for sub in ["models", "sheets", "bom", "views"] {
        fs::create_dir(dir.join(sub))?;
    }
    for id in m.ids() {
        export(p, m, id, &dir.join("models").join(format!("{id}.step")))?;
    }
    let mut views = BTreeMap::new();
    let mut bom_subjects = BTreeSet::new();
    for id in cadex::design_tree::roots(p)? {
        let relative = format!("views/{id}.html");
        cadex::viewer::write_project(p, m, id, &dir.join(&relative))?;
        views.insert(id, relative);
        if m.purchases().contains_key(id) {
            bom_subjects.insert(id);
        }
    }
    let mut flat_patterns = BTreeMap::new();
    let mut bend_schedules = BTreeMap::new();
    for part in &p.parts {
        let part_id = project::id(part)?;
        if m.purchases().contains_key(part_id) || vendor_internals.contains(part_id) {
            continue;
        }
        if part["features"][0]["op"] == "bent_tube" {
            let row = cadex::tube_routing::part_schedule(p, &project::evaluated_spec(p, part)?, 1)?;
            bend_schedules.insert(part_id, format!("bends/{part_id}.csv"));
            let folder = dir.join("bends");
            fs::create_dir_all(&folder)?;
            fs::write(
                folder.join(format!("{part_id}.json")),
                serde_json::to_vec_pretty(&row)?,
            )?;
            cadex::tube_routing::write_csv(
                &[row],
                File::create(folder.join(format!("{part_id}.csv")))?,
            )?;
        }
        let Some(feature) = part["features"].as_array().and_then(|a| {
            a.iter()
                .find(|f| cadex::sheet_metal::is_developable_feature(f))
        }) else {
            continue;
        };
        if part["features"].as_array().unwrap().len() != 1 || part.get("source").is_some() {
            flat_patterns.insert(
                part_id,
                json!({"exported":false,"reason":"Additional geometry has no developed mapping"}),
            );
            continue;
        }
        let feature_id = feature["id"]
            .as_str()
            .context("Missing sheet-metal feature id")?;
        let folder = dir.join("flats");
        fs::create_dir_all(&folder)?;
        let report = cadex::sheet_metal::write_flat_dxf(
            &project::evaluated_spec(p, part)?,
            feature_id,
            File::create(folder.join(format!("{part_id}.dxf")))?,
        )?;
        fs::write(
            folder.join(format!("{part_id}.json")),
            serde_json::to_vec_pretty(&report)?,
        )?;
        flat_patterns.insert(part_id, json!({"exported":true,"feature":feature_id}));
    }
    for d in &p.drawings {
        let id = project::id(d)?;
        let rendered = sheet(p, m, id)?;
        for ext in ["pdf", "svg", "dxf"] {
            rendered
                .write(&dir.join("sheets").join(format!("{id}.{ext}")))
                .map_err(anyhow::Error::msg)?;
        }
    }
    for a in &p.assemblies {
        let id = project::id(a)?;
        if vendor_internals.contains(id) {
            continue;
        }
        let cuts = cadex::fabrication::cut_list(p, m, id)?;
        if cuts.as_array().is_some_and(|v| !v.is_empty()) {
            fs::create_dir_all(dir.join("cuts"))?;
            cadex::fabrication::write_cut_list(&cuts, &dir.join("cuts").join(format!("{id}.csv")))?;
        }
        bom_subjects.insert(id);
    }
    for id in bom_subjects {
        cadex::purchasing::write_bom_csv(
            File::create(dir.join("bom").join(format!("{id}.csv")))?,
            m.bom(id)?.as_array().context("Expected BOM array")?,
        )?;
    }
    let mut setup_files = BTreeMap::new();
    if !p.hole_setups.is_empty() {
        fs::create_dir(dir.join("setups"))?;
    }
    for spec in &p.hole_setups {
        let map = cadex::hole_map::measure(m, spec)?;
        let csv = format!("setups/{}.csv", map.id);
        let pdf = format!("setups/{}.pdf", map.id);
        map.write_csv(File::create(dir.join(&csv))?)?;
        fs::write(dir.join(&pdf), map.pdf()?)?;
        setup_files.insert(map.id,json!({"ref":map.subject,"occurrence":map.occurrence,"number":map.number,"pdf":pdf,"csv":csv}));
    }
    fs::write(dir.join("design.json"), source_bytes)?;
    let mut files = BTreeMap::new();
    for folder in [
        "", "models", "sheets", "bom", "flats", "cuts", "bends", "views", "setups",
    ] {
        if !dir.join(folder).is_dir() {
            continue;
        }
        for entry in fs::read_dir(dir.join(folder))? {
            let path = entry?.path();
            if path.is_file() {
                files.insert(
                    path.strip_prefix(dir)?.to_string_lossy().replace('\\', "/"),
                    hash(&fs::read(path)?),
                );
            }
        }
    }
    let sheets: BTreeMap<_, _> = p
        .parts
        .iter()
        .chain(&p.assemblies)
        .map(|obj| {
            let ids = p
                .drawings
                .iter()
                .filter(|d| d["ref"] == obj["id"])
                .map(|d| d["id"].clone())
                .collect::<Vec<_>>();
            (obj["id"].as_str().unwrap(), ids)
        })
        .collect();
    let mut manifest = json!({"cadex_version":env!("CARGO_PKG_VERSION"),"source_revision":revision,"validation":validation,"drawing_coverage":sheets,"views":views,"flat_patterns":flat_patterns,"sha256":files});
    if !bend_schedules.is_empty() {
        manifest["bend_schedules"] = json!(bend_schedules);
    }
    if !setup_files.is_empty() {
        manifest["hole_setups"] = json!(setup_files);
    }
    for (key, definitions) in [
        ("purchased_parts", &p.parts),
        ("purchased_assemblies", &p.assemblies),
    ] {
        let entries: BTreeMap<_, _> = definitions
            .iter()
            .filter_map(|spec| {
                let id = spec["id"].as_str()?;
                Some((id, m.purchases().get(id)?))
            })
            .collect();
        if !entries.is_empty() {
            manifest[key] = json!(entries);
        }
    }
    if !vendor_internals.is_empty() {
        manifest["vendor_internal_definitions"] = json!(vendor_internals);
    }
    fs::write(
        dir.join("manifest.json"),
        serde_json::to_vec_pretty(&manifest)?,
    )?;
    fs::rename(dir, out)?;
    Ok(json!({"output":out,"manifest":manifest}))
}
fn execute(cmd: Command) -> Result<Value> {
    use Command::*;
    let path = match &cmd {
        Configurations { project, validate } => return family_cli::list(project, *validate),
        CompareConfigurations {
            project,
            before,
            after,
            object,
        } => return family_cli::compare(project, before, after, object.as_deref()),
        Configure {
            project,
            name,
            output,
            expect,
        } => return family_cli::configure(project, name, output, expect.as_deref()),
        PackageFamily {
            project,
            output,
            expect,
            manufacturing,
        } => return family_cli::issue(project, output, expect.as_deref(), *manufacturing),
        VerifyFamily {
            directory,
            manufacturing,
        } => return cadex::package_verify::verify_family(directory, *manufacturing),
        VerifyPackage {
            directory,
            manufacturing,
        } => {
            return Ok(serde_json::to_value(cadex::package_verify::verify(
                directory,
                *manufacturing,
            ))?);
        }
        View {
            project,
            object,
            port,
            no_open,
            section,
        } => {
            cadex::watch::view_with_section(
                project.clone(),
                object.clone(),
                *port,
                !no_open,
                section.cut(),
            )?;
            return Ok(json!({}));
        }
        Catalog => return Ok(cadex::design_tree::catalog()),
        Compare {
            before,
            after,
            object,
        } => {
            let left = fs::read(before)
                .with_context(|| format!("Reading before project {}", before.display()))?;
            let right = fs::read(after)
                .with_context(|| format!("Reading after project {}", after.display()))?;
            return cadex::compare::report(&left, &right, object.as_deref());
        }
        CompareMaterial {
            before,
            after,
            object,
            output,
            occurrence,
        } => {
            return cadex::material_difference::issue(
                &fs::read(before)
                    .with_context(|| format!("Reading before project {}", before.display()))?,
                &fs::read(after)
                    .with_context(|| format!("Reading after project {}", after.display()))?,
                object,
                occurrence.as_deref(),
                output,
            );
        }
        SurfaceDeviation {
            before,
            after,
            object,
            occurrence,
            face_grid,
            edge_intervals,
        } => {
            return cadex::material_difference::deviation(
                &fs::read(before)?,
                &fs::read(after)?,
                object,
                occurrence.as_deref(),
                *face_grid,
                *edge_intervals,
            );
        }
        History { project } => return cadex::history::list(project),
        Restore {
            project,
            snapshot,
            preview,
            revision,
        } => {
            let stored = cadex::history::read(project, snapshot)?;
            let recovered = cadex::json_io::project(&stored)?;
            let current = match fs::read(project) {
                Ok(data) => Some(hash(&data)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(e.into()),
            };
            ensure!(
                revision.is_none() || revision == &current,
                "Source revision mismatch"
            );
            let validation = validate(&recovered, &Model::build(&recovered)?)?;
            if !preview {
                save_bytes(project, &stored, current.as_deref())?;
            }
            return Ok(
                json!({"preview":preview,"snapshot":snapshot,"previous_revision":current,"validation":validation}),
            );
        }
        Init { project } => return Ok(json!({"revision":save(project,&project::empty(),None)?})),
        Watch {
            project,
            object,
            port,
        } => {
            cadex::watch::run(project.clone(), object.clone(), *port)?;
            return Ok(json!({}));
        }
        Example { name, output } => {
            let source = bundled::get(bundled::EXAMPLES, name)?;
            if let Some(path) = output {
                let revision = save_bytes(path, source.as_bytes(), None)?;
                return Ok(json!({"example":name,"path":path,"revision":revision}));
            }
            return Ok(serde_json::from_str(source)?);
        }
        Guide { topic } => {
            let markdown = bundled::get(bundled::GUIDES, topic)?;
            return Ok(json!({"topic":topic, "markdown":markdown}));
        }
        DiagnoseStep { file } => {
            let mut diagnosis = cadex::step_repair::diagnose(&fs::read(file)?)?;
            diagnosis["source_path"] = json!(fs::canonicalize(file)?);
            return Ok(diagnosis);
        }
        RepairStep {
            file,
            output,
            max_deviation_mm,
        } => {
            return cadex::step_repair::write_bundle(file, output, *max_deviation_mm);
        }
        InspectStep { file } => {
            let shape = Shape(cadex::step::read_solids(&fs::read(file)?)?);
            ensure!(!shape.0.is_empty(), "No STEP solids");
            for solid in &shape.0 {
                cadex::integrity::validate(solid)?;
            }
            return Ok(shape.measurements());
        }
        SolveSketch { file } => {
            let input = cadex::json_io::value(&fs::read(file)?)?;
            return cadex::parts::solve_sketch(
                input.get("sketch").unwrap_or(&input),
                &input["parameters"],
            );
        }
        ImportStep { project, .. }
        | Capture { project, .. }
        | Sweep { project, .. }
        | Probe { project, .. }
        | MaterialLine { project, .. }
        | Flat { project, .. }
        | HolePosition { project, .. }
        | HoleMap { project, .. }
        | Threads { project, .. }
        | Profile { project, .. }
        | Section { project, .. }
        | Tree { project, .. }
        | Mass { project, .. }
        | CutList { project, .. }
        | BendSchedule { project, .. }
        | Surface { project, .. }
        | InspectionForm { project, .. }
        | InspectionReport { project, .. }
        | CheckReport { project, .. }
        | DatumReport { project, .. }
        | Axes { project, .. }
        | Clearance { project, .. } => project,
        Inspect { project }
        | Apply { project, .. }
        | Validate { project }
        | Measure { project, .. }
        | Bom { project, .. }
        | Interference { project, .. }
        | Export { project, .. }
        | ExportMotion { project, .. }
        | DrawingBook { project, .. }
        | Package { project, .. } => project,
    };
    let (mut p, bytes) = read(path)?;
    let rev = hash(&bytes);
    let snapshot = matches!(&cmd, Package { .. } | InspectionForm { .. }).then_some(bytes);
    if let Sweep {
        assembly,
        parameter,
        start,
        end,
        steps,
        ..
    } = &cmd
    {
        return cadex::motion::sweep(&p, assembly, parameter, *start, *end, *steps);
    }
    if let ImportStep {
        project,
        id,
        file,
        repair_within_mm,
    } = cmd
    {
        let source = fs::read(file)?;
        let imported = match repair_within_mm {
            Some(cap) => cadex::step_repair::import(&mut p, &id, &source, cap)?,
            None => project::import_step(&mut p, &id, &source)?,
        };
        validate(&p, &Model::build(&p)?)?;
        return Ok(json!({"imported":imported,"revision":save(&project,&p,Some(&rev))?}));
    }
    if matches!(&cmd, Inspect { .. }) {
        return Ok(json!({"revision":rev,"project":p}));
    }
    if let Apply {
        project,
        commands,
        preview,
        revision,
    } = cmd
    {
        ensure!(
            revision.as_ref().is_none_or(|r| r == &rev),
            "Source revision mismatch"
        );
        let mut data = String::new();
        if commands == "-" {
            std::io::stdin().read_to_string(&mut data)?;
        } else {
            data = fs::read_to_string(commands)?;
        }
        project::apply(&mut p, &cadex::json_io::value(data.as_bytes())?)?;
        let m = Model::build(&p)?;
        let validation = validate(&p, &m)?;
        let measurements: BTreeMap<_, _> = m
            .ids()
            .into_iter()
            .map(|id| Ok((id, m.shape(id)?.measurements())))
            .collect::<Result<_>>()?;
        let rev = if preview {
            rev
        } else {
            save(&project, &p, Some(&rev))?
        };
        return Ok(
            json!({"revision":rev,"preview":preview,"validation":validation,"measurements":measurements}),
        );
    }
    let m = Model::build(&p)?;
    match cmd {
        Capture {
            object,
            output,
            view,
            mode,
            width,
            height,
            occurrence,
            explode,
            scope,
            separation,
            section,
            project,
        } => {
            ensure!(
                output
                    .extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.eq_ignore_ascii_case("png")),
                "3D capture output must have a .png extension"
            );
            if let Ok(existing) = output.canonicalize() {
                ensure!(
                    existing != project.canonicalize()?,
                    "Output would overwrite project"
                );
            }
            fs::create_dir_all(parent(&output))?;
            let mut file = NamedTempFile::new_in(parent(&output))?;
            let presentations = explode
                .as_ref()
                .map(|_| cadex::exploded::report(&p, &m, &object))
                .transpose()?;
            let preset = if let (Some(report), Some(drawing)) = (&presentations, explode) {
                Some((
                    cadex::exploded::select(report, &drawing, scope.as_deref())?,
                    separation.unwrap_or(100.),
                ))
            } else {
                None
            };
            let picture = cadex::capture::write_presentation(
                &m,
                &object,
                &cadex::capture::Options {
                    view,
                    mode,
                    width,
                    height,
                    occurrence,
                },
                section.cut(),
                preset,
                &mut file,
            )?;
            file.persist(&output)?;
            Ok(json!({"output":output,"id":object,"revision":rev,"capture":picture}))
        }
        Threads {
            object, occurrence, ..
        } => cadex::threads::inspect(&m, &object, occurrence.as_deref()),
        Tree { id, .. } => cadex::design_tree::tree(&p, &m, id.as_deref()),
        HolePosition {
            setup,
            template,
            readings,
            coordinates,
            plot,
            ..
        } => cadex::hole_position::run(
            &p,
            &m,
            &setup,
            &rev,
            cadex::hole_position::Options {
                template,
                readings,
                coordinates,
                plot,
            },
        ),
        HoleMap {
            project,
            setup,
            csv,
            pdf,
        } => {
            let map = cadex::hole_map::measure(&m, cadex::hole_map::definition(&p, &setup)?)?;
            let mut requested = Vec::new();
            if let Some(path) = csv {
                let mut content = Vec::new();
                map.write_csv(&mut content)?;
                requested.push((path, "csv", content));
            }
            if let Some(path) = pdf {
                requested.push((path, "pdf", map.pdf()?));
            }
            for (path, ext, _) in &requested {
                ensure!(
                    path.extension()
                        .and_then(|s| s.to_str())
                        .is_some_and(|s| s.eq_ignore_ascii_case(ext)),
                    "Expected .{ext} setup output"
                );
                ensure!(
                    path.canonicalize().ok().as_ref() != Some(&project.canonicalize()?),
                    "Output would overwrite project"
                );
            }
            let mut staged = Vec::new();
            for (path, _, content) in requested {
                fs::create_dir_all(parent(&path))?;
                let mut temp = NamedTempFile::new_in(parent(&path))?;
                temp.write_all(&content)?;
                temp.as_file().sync_all()?;
                staged.push((temp, path));
            }
            for (temp, path) in staged {
                temp.persist(path)?;
            }
            Ok(serde_json::to_value(map)?)
        }
        Profile {
            project,
            object,
            output,
            point,
            normal,
            x_axis,
            chord_tolerance,
        } => {
            ensure!(
                output
                    .extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.eq_ignore_ascii_case("dxf")),
                "Profile output must have a .dxf extension"
            );
            if let Ok(existing) = output.canonicalize() {
                ensure!(
                    existing != project.canonicalize()?,
                    "Output would overwrite project"
                );
            }
            fs::create_dir_all(parent(&output))?;
            let mut file = NamedTempFile::new_in(parent(&output))?;
            let report = cadex::profile::write(
                m.shape(&object)?,
                triple(point)?,
                normal.map(triple).transpose()?,
                x_axis.map(triple).transpose()?,
                chord_tolerance,
                &mut file,
            )?;
            file.persist(&output)?;
            Ok(json!({"output":output,"id":object,"revision":rev,"profile":report}))
        }
        Section {
            project,
            object,
            point,
            normal,
            x_axis,
            chord_tolerance,
            dxf,
        } => {
            let point = triple(point)?;
            let normal = triple(normal)?;
            let x_axis = x_axis.map(triple).transpose()?;
            let mut data = Vec::new();
            if let Some(path) = &dxf {
                ensure!(
                    path.extension()
                        .and_then(|s| s.to_str())
                        .is_some_and(|s| s.eq_ignore_ascii_case("dxf")),
                    "Section output must have a .dxf extension"
                );
                if let Ok(existing) = path.canonicalize() {
                    ensure!(
                        existing != project.canonicalize()?,
                        "Output would overwrite project"
                    );
                }
            }
            let writer = dxf.as_ref().map(|_| &mut data as &mut dyn Write);
            let mut report = cadex::section::inspect(
                &m,
                &object,
                point,
                normal,
                x_axis,
                chord_tolerance,
                writer,
            )?;
            if let Some(path) = dxf {
                fs::create_dir_all(parent(&path))?;
                let mut file = NamedTempFile::new_in(parent(&path))?;
                file.write_all(&data)?;
                file.persist(&path)?;
                report["output"] = json!(path);
            }
            report["revision"] = json!(rev);
            Ok(report)
        }
        Flat {
            project,
            part,
            feature,
            dxf,
        } => {
            let spec = project::evaluated_spec(
                &p,
                p.parts
                    .iter()
                    .find(|s| s["id"] == part)
                    .context("Unknown sheet-metal part")?,
            )?;
            if let Some(path) = dxf {
                if let Ok(out) = path.canonicalize() {
                    ensure!(
                        out != project.canonicalize()?,
                        "Output would overwrite project"
                    );
                }
                fs::create_dir_all(parent(&path))?;
                let mut file = NamedTempFile::new_in(parent(&path))?;
                let report = cadex::sheet_metal::write_flat_dxf(&spec, &feature, &mut file)?;
                file.persist(&path)?;
                Ok(json!({"output":path,"pattern":report}))
            } else {
                cadex::sheet_metal::flat_pattern(&spec, &feature)
            }
        }
        Probe {
            object, x, y, z, ..
        } => {
            ensure!(
                [x, y, z].iter().all(|n| n.is_finite()),
                "Probe coordinates must be finite"
            );
            let pt = cadrum::DVec3::new(x, y, z);
            let containing = m
                .shape(&object)?
                .0
                .iter()
                .enumerate()
                .filter(|(_, s)| s.contains(pt))
                .map(|(i, _)| i)
                .collect::<Vec<_>>();
            Ok(
                json!({"object":object,"point_mm":[x,y,z],"inside":!containing.is_empty(),"containing_solid_indices":containing}),
            )
        }
        Validate { .. } => validate(&p, &m),
        InspectionForm {
            drawing, output, ..
        } => cadex::first_article::form(
            &p,
            &m,
            &drawing,
            &rev,
            snapshot
                .as_deref()
                .context("Missing issued project snapshot")?,
            &output,
        ),
        InspectionReport {
            drawing, readings, ..
        } => cadex::first_article::report(&p, &m, &drawing, &rev, &readings),
        CheckReport { id, .. } => m.check_report(&p, &id),
        Surface {
            object,
            x,
            y,
            z,
            occurrence,
            tolerance,
            ..
        } => cadex::inspection::surface(&m, &object, occurrence.as_deref(), [x, y, z], tolerance),
        MaterialLine {
            assembly,
            first,
            second,
            from,
            to,
            ..
        } => cadex::material_line::inspect(
            &m,
            &assembly,
            [&first, &second],
            triple(from)?,
            triple(to)?,
        ),
        Measure { object, .. } => Ok(m.shape(&object)?.measurements()),
        Mass { object, .. } => cadex::mass::properties(&p, &m, &object),
        CutList { assembly, .. } => cadex::fabrication::cut_list(&p, &m, &assembly),
        BendSchedule {
            project,
            object,
            csv,
        } => {
            let rows = cadex::tube_routing::schedule(&p, &m, &object)?;
            let frames = cadex::tube_routing::installed_frames(&p, &m, &object)?;
            if let Some(path) = csv {
                if let Ok(out) = path.canonicalize() {
                    ensure!(
                        out != project.canonicalize()?,
                        "Output would overwrite project"
                    );
                }
                fs::create_dir_all(parent(&path))?;
                let mut file = NamedTempFile::new_in(parent(&path))?;
                cadex::tube_routing::write_csv(&rows, &mut file)?;
                file.persist(&path)?;
            }
            Ok(
                json!({"object":object,"revision":rev,"coordinate_frame":"part_definition",
                "routes":rows,"installed":frames}),
            )
        }
        Clearance {
            assembly,
            first,
            second,
            ..
        } => cadex::inspection::clearance(&m, &assembly, &first, &second),
        Bom {
            object, physical, ..
        } => {
            if physical {
                m.physical_bom(&object)
            } else {
                m.bom(&object)
            }
        }
        DatumReport {
            object,
            name,
            occurrence,
            ..
        } => cadex::geometric_datums::report(&p, &m, &object, &name, occurrence.as_deref()),
        Axes {
            object,
            first,
            second,
            first_point,
            second_point,
            pick_tolerance,
            ..
        } => {
            let first_point = first_point
                .try_into()
                .map_err(|_| anyhow::anyhow!("Expected three first-point coordinates"))?;
            let second_point = second_point
                .try_into()
                .map_err(|_| anyhow::anyhow!("Expected three second-point coordinates"))?;
            cadex::axes::inspect(
                &m,
                &object,
                (&first, first_point),
                (&second, second_point),
                pick_tolerance,
            )
        }
        Interference { assembly, .. } => m.clashes(&assembly),
        Export {
            id,
            output,
            project,
        } => {
            if let Ok(out) = output.canonicalize() {
                ensure!(
                    out != project.canonicalize()?,
                    "Output would overwrite project"
                );
            }
            fs::create_dir_all(parent(&output))?;
            let tmp = Builder::new().tempdir_in(parent(&output))?;
            let tempout = tmp
                .path()
                .join(output.file_name().context("Expected a filename")?);
            export(&p, &m, &id, &tempout)?;
            let mut file = NamedTempFile::new_in(parent(&output))?;
            std::io::copy(&mut File::open(tempout)?, &mut file)?;
            file.persist(&output)?;
            Ok(json!({"output":output,"id":id,"revision":rev}))
        }
        ExportMotion {
            assembly,
            directory,
            target,
            ..
        } => motion_export_cli::write(&p, &m, &assembly, &directory, target, &rev),
        DrawingBook {
            project,
            output,
            sheets,
            include_setups,
        } => {
            if let Ok(existing) = output.canonicalize() {
                ensure!(
                    existing != project.canonicalize()?,
                    "Output would overwrite project"
                );
            }
            let mut report =
                drawings::write_book_with_setups(&p, &m, &sheets, include_setups, &output)?;
            report["revision"] = json!(rev);
            Ok(report)
        }
        Package { output, .. } => package(
            &p,
            &m,
            &rev,
            snapshot.as_deref().context("Missing project snapshot")?,
            &output,
        ),
        _ => unreachable!(),
    }
}
fn main() {
    let cli = Cli::try_parse().unwrap_or_else(|e| {
        if e.use_stderr() {
            println!("{}", json!({"ok":false,"error":e.to_string()}));
            std::process::exit(e.exit_code());
        }
        e.exit()
    });
    let evaluating_position = matches!(
        &cli.command,
        Command::HolePosition {
            readings: Some(_),
            ..
        }
    );
    let evaluating_readings = matches!(&cli.command, Command::InspectionReport { .. });
    let verifying = matches!(
        &cli.command,
        Command::VerifyPackage { .. } | Command::VerifyFamily { .. }
    );
    match execute(cli.command) {
        Ok(result) if evaluating_position && result["passed"] != true => {
            println!(
                "{}",
                json!({"ok":false,"error":"Hole-position record contains missing or out-of-tolerance centers","result":result})
            );
            std::process::exit(1);
        }
        Ok(result) if evaluating_readings && result["passed"] != true => {
            println!(
                "{}",
                json!({"ok":false,"error":"First-article record has missing or out-of-tolerance readings","result":result})
            );
            std::process::exit(1);
        }
        Ok(result) if verifying && result["passed"] != true => {
            println!(
                "{}",
                json!({"ok":false,"error":"Package verification failed","result":result})
            );
            std::process::exit(1);
        }
        Ok(result) => println!("{}", json!({"ok":true,"result":result})),
        Err(e) => {
            let mut error = json!({"ok":false,"error":format!("{e:#}")});
            if let Some(failure) = e.downcast_ref::<project::CheckFailure>() {
                error["check"] = failure.0.clone();
            }
            println!("{error}");
            std::process::exit(1)
        }
    }
}
