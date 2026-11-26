//! Assemble kernel-generated part representations into a STEP product tree.
//! B-rep geometry remains verbatim apart from renumbering STEP entity references.
mod kinematics;
mod verification;
use crate::{assemblies::Occurrence, project::Model};
use anyhow::{Context, Result, ensure};
use cadrum::Solid;
pub use kinematics::write_ap242_motion;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    io::Write,
    sync::Mutex,
};
pub(crate) use verification::Signature;
pub use verification::verify_roundtrip;
pub(crate) use verification::verify_shapes;

// The OCCT STEP translator shares process-wide controller and unit state.
// Independent transfers (including imports in different model builds) must
// not overlap. Geometry construction and B-rep validation run outside this lock.
static TRANSFER: Mutex<()> = Mutex::new(());

/// Translate one in-memory STEP document to positioned OCCT solids.
pub fn read_solids(mut source: &[u8]) -> Result<Vec<Solid>> {
    let _transfer = TRANSFER.lock().unwrap_or_else(|err| err.into_inner());
    Ok(Solid::read_step(&mut source)?)
}

pub(crate) fn write_solids(solids: &[Solid], sink: &mut Vec<u8>) -> Result<()> {
    let _transfer = TRANSFER.lock().unwrap_or_else(|err| err.into_inner());
    Ok(Solid::write_step(solids, sink)?)
}

#[derive(Clone, Copy)]
struct Product {
    definition: usize,
    representation: usize,
    origin: usize,
    context: usize,
    product_context: usize,
    definition_context: usize,
}
#[derive(Default)]
struct File {
    header: String,
    records: Vec<String>,
    ap242: bool,
    // A local usage is keyed by its parent product definition and occurrence name.
    usages: BTreeMap<(usize, String), usize>,
}

/// Scan only outside STEP string literals. Two apostrophes encode an apostrophe.
fn delimiters(s: &str, target: u8) -> impl Iterator<Item = usize> + '_ {
    let mut quoted = false;
    s.bytes().enumerate().filter_map(move |(i, c)| {
        if c == b'\'' {
            quoted = !quoted;
        }
        (!quoted && c == target).then_some(i)
    })
}

fn quote(s: &str) -> String {
    let mut value = String::from("'");
    for c in s.chars() {
        match c {
            '\'' => value.push_str("''"),
            '\\' => value.push_str("\\\\"),
            ' '..='~' => value.push(c),
            c => {
                value.push_str("\\X2\\");
                for code in c.encode_utf16(&mut [0; 2]) {
                    write!(value, "{code:04X}").unwrap();
                }
                value.push_str("\\X0\\");
            }
        }
    }
    value.push('\'');
    value
}

impl File {
    fn add(&mut self, record: String) -> usize {
        self.records.push(record);
        self.records.len()
    }
    fn named_part(&mut self, model: &Model, name: &str) -> Result<Product> {
        let bytes = crate::step_trim::write_part(&model.shape(name)?.0)
            .with_context(|| format!("STEP definition {name}"))?;
        let text = std::str::from_utf8(&bytes)?;
        let (header, data) = text
            .split_once("DATA;")
            .context("STEP writer omitted DATA section")?;
        if self.header.is_empty() && self.ap242 {
            self.header = kinematics::HEADER.to_string();
        } else if self.header.is_empty() {
            self.header = header.to_owned();
        }
        let (data, _) = data
            .rsplit_once("ENDSEC;")
            .context("STEP writer omitted ENDSEC")?;
        let offset = self.records.len();
        let mut types = BTreeMap::<String, (usize, Vec<usize>)>::new();
        let mut previous = 0;
        for end in delimiters(data, b';') {
            let line = data[previous..end].trim();
            previous = end + 1;
            let (id, rhs) = line
                .split_once('=')
                .context("Expected STEP entity assignment")?;
            let id: usize = id
                .trim()
                .strip_prefix('#')
                .context("Expected STEP entity label")?
                .parse()?;
            ensure!(
                id + offset == self.records.len() + 1,
                "Unexpected kernel STEP entity numbering"
            );
            let rhs = rhs.trim();
            let typ = rhs
                .split_once('(')
                .context("Expected typed STEP entity")?
                .0
                .trim();
            let mut refs = vec![];
            let mut rewritten = String::with_capacity(rhs.len());
            let mut pos = 0;
            for pound in delimiters(rhs, b'#') {
                let digits = &rhs[pound + 1..];
                let len = digits.bytes().take_while(u8::is_ascii_digit).count();
                let n: usize = digits[..len].parse()?;
                refs.push(n + offset);
                rewritten.push_str(&rhs[pos..pound]);
                write!(rewritten, "#{}", n + offset)?;
                pos = pound + 1 + len;
            }
            rewritten.push_str(&rhs[pos..]);
            if typ == "PRODUCT" {
                let c = refs.first().context("Product missing context")?;
                rewritten = format!(
                    "PRODUCT({0},{0},'',(#{c}))",
                    quote(model.product_name(name)?)
                );
            }
            if self.ap242 && typ == "APPLICATION_PROTOCOL_DEFINITION" {
                let context = refs.first().context("Missing application context")?;
                rewritten = format!(
                    "APPLICATION_PROTOCOL_DEFINITION('international standard','ap242_managed_model_based_3d_engineering_mim_lf',2020,#{context})"
                );
            }
            if self.ap242 && typ == "APPLICATION_CONTEXT" {
                rewritten = "APPLICATION_CONTEXT('managed model based 3d engineering')".into();
            }
            let global = self.add(rewritten);
            if matches!(
                typ,
                "ADVANCED_BREP_SHAPE_REPRESENTATION"
                    | "SHAPE_REPRESENTATION"
                    | "PRODUCT_DEFINITION"
                    | "PRODUCT_CONTEXT"
                    | "PRODUCT_DEFINITION_CONTEXT"
            ) {
                ensure!(
                    types.insert(typ.into(), (global, refs)).is_none(),
                    "Multiple {typ} entities in single solid export"
                );
            }
        }
        let (rep, refs) = types
            .get("ADVANCED_BREP_SHAPE_REPRESENTATION")
            .or_else(|| types.get("SHAPE_REPRESENTATION"))
            .context("Missing solid representation")?;
        let entity = |key: &str| {
            types
                .get(key)
                .map(|v| v.0)
                .with_context(|| format!("Missing {key}"))
        };
        Ok(Product {
            definition: entity("PRODUCT_DEFINITION")?,
            representation: *rep,
            origin: *refs.first().context("Missing local placement")?,
            context: *refs.last().context("Missing geometry context")?,
            product_context: entity("PRODUCT_CONTEXT")?,
            definition_context: entity("PRODUCT_DEFINITION_CONTEXT")?,
        })
    }
    fn axis(&mut self, m: [f64; 16]) -> usize {
        let xyz = |x: f64, y: f64, z: f64| format!("({x:.16E},{y:.16E},{z:.16E})");
        let p = self.add(format!("CARTESIAN_POINT('',{})", xyz(m[3], m[7], m[11])));
        let z = self.add(format!("DIRECTION('',{})", xyz(m[2], m[6], m[10])));
        let x = self.add(format!("DIRECTION('',{})", xyz(m[0], m[4], m[8])));
        self.add(format!("AXIS2_PLACEMENT_3D('',#{p},#{z},#{x})"))
    }
    fn assembly(
        &mut self,
        name: &str,
        children: &[Occurrence],
        defs: &BTreeMap<String, Product>,
    ) -> Product {
        let common = defs[&children[0].reference];
        let prod = self.add(format!(
            "PRODUCT({0},{0},'',(#{1}))",
            quote(name),
            common.product_context
        ));
        let form = self.add(format!("PRODUCT_DEFINITION_FORMATION('','',#{prod})"));
        let definition = self.add(format!(
            "PRODUCT_DEFINITION('design','',#{form},#{})",
            common.definition_context
        ));
        let shape = self.add(format!("PRODUCT_DEFINITION_SHAPE('','',#{definition})"));
        let axes = children
            .iter()
            .map(|c| self.axis(c.transform))
            .collect::<Vec<_>>();
        // A transformed relation requires two distinct representation contexts.
        let (context, origin) = if self.ap242 {
            (
                self.add(self.records[common.context - 1].clone()),
                self.axis(glam::DMat4::IDENTITY.to_cols_array()),
            )
        } else {
            (common.context, common.origin)
        };
        let mut positions = format!("#{origin}");
        for axis in &axes {
            write!(positions, ",#{axis}").unwrap();
        }
        let representation = self.add(format!(
            "SHAPE_REPRESENTATION('',({positions}),#{})",
            context
        ));
        self.add(format!(
            "SHAPE_DEFINITION_REPRESENTATION(#{shape},#{representation})"
        ));
        self.add(format!(
            "PRODUCT_RELATED_PRODUCT_CATEGORY('assembly',$,(#{prod}))"
        ));
        for (i, (instance, axis)) in children.iter().zip(axes).enumerate() {
            let child = defs[&instance.reference];
            let usage = self.add(format!(
                "NEXT_ASSEMBLY_USAGE_OCCURRENCE('{}',{},'',#{definition},#{},$)",
                i + 1,
                quote(&instance.path),
                child.definition
            ));
            if self.ap242 {
                self.usages
                    .insert((definition, instance.path.clone()), usage);
            }
            let placement = self.add(format!("PRODUCT_DEFINITION_SHAPE('Placement','',#{usage})"));
            let transform = self.add(format!(
                "ITEM_DEFINED_TRANSFORMATION('','',#{},#{axis})",
                child.origin
            ));
            let relation=self.add(format!("( REPRESENTATION_RELATIONSHIP('','',#{},#{representation}) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#{transform}) SHAPE_REPRESENTATION_RELATIONSHIP() )",child.representation));
            self.add(format!(
                "CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#{relation},#{placement})"
            ));
        }
        Product {
            definition,
            representation,
            origin,
            context,
            ..common
        }
    }
}

/// Emit each referenced definition once. Positioned instances retain their names
/// and local rigid placements, including through nested subassemblies.
pub fn write(model: &Model, root: &str, out: impl Write) -> Result<()> {
    let (file, _) = product_tree(model, root, false)?;
    file.emit(out)
}

fn product_tree(
    model: &Model,
    root: &str,
    ap242: bool,
) -> Result<(File, BTreeMap<String, Product>)> {
    let mut todo = vec![root.to_owned()];
    let mut needed = BTreeSet::new();
    while let Some(name) = todo.pop() {
        if needed.insert(name.clone()) {
            todo.extend(model.children(&name)?.iter().map(|c| c.reference.clone()));
        }
    }
    let mut file = File {
        ap242,
        ..Default::default()
    };
    let mut defs = BTreeMap::new();
    while !needed.is_empty() {
        let count = needed.len();
        for name in needed.iter().cloned().collect::<Vec<_>>() {
            let children = model.children(&name)?;
            if !children.iter().all(|c| defs.contains_key(&c.reference)) {
                continue;
            }
            let product = if children.is_empty() {
                file.named_part(model, &name)?
            } else {
                file.assembly(model.product_name(&name)?, children, &defs)
            };
            defs.insert(name.clone(), product);
            needed.remove(&name);
        }
        ensure!(needed.len() < count, "Cyclic STEP product definitions");
    }
    Ok((file, defs))
}

impl File {
    fn emit(&self, out: impl Write) -> Result<()> {
        let mut out = std::io::BufWriter::new(out);
        writeln!(out, "{}DATA;", self.header)?;
        for (i, record) in self.records.iter().enumerate() {
            writeln!(out, "#{} = {record};", i + 1)?;
        }
        writeln!(out, "ENDSEC;\nEND-ISO-10303-21;")?;
        out.flush()?;
        Ok(())
    }
}
