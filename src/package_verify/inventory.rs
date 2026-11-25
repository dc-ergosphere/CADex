use crate::{
    design_tree,
    project::{Project, id, ordered_parts},
    purchasing::Purchase,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub(super) type Quantities<'a> = BTreeMap<&'a str, u64>;
pub(super) struct Inventory<'a> {
    pub required: BTreeSet<String>,
    pub roots: BTreeSet<&'a str>,
    pub orders: BTreeMap<&'a str, Quantities<'a>>,
    pub bom_subjects: BTreeSet<&'a str>,
    pub cuts: BTreeMap<&'a str, Quantities<'a>>,
    pub bends: BTreeSet<&'a str>,
    pub sheets: BTreeMap<&'a str, BTreeSet<&'a str>>,
    pub purchases: BTreeMap<&'a str, Purchase>,
    pub assembly_ids: BTreeSet<&'a str>,
    pub flats: BTreeMap<&'a str, (&'a str, bool)>,
    pub internals: BTreeSet<&'a str>,
    pub hole_setups: BTreeMap<&'a str, Value>,
}

impl<'a> Inventory<'a> {
    pub fn from_source(p: &'a Project, views: bool) -> Result<Self> {
        ensure!(
            p.format == "cadex/1" && p.units == "mm",
            "Expected cadex/1 in millimetres"
        );
        ensure!(
            !p.parts.is_empty(),
            "A manufacturing package needs at least one part"
        );
        let mut required = BTreeSet::from(["design.json".to_owned()]);
        let mut sheets = BTreeMap::new();
        let mut names = BTreeSet::new();
        let mut purchases = BTreeMap::new();
        for obj in p.parts.iter().chain(&p.assemblies) {
            let name = id(obj)?;
            ensure!(
                names.insert(name.to_ascii_lowercase()),
                "Duplicate definition {name}"
            );
            sheets.insert(name, BTreeSet::new());
            required.insert(format!("models/{name}.step"));
            if let Some(buy) = Purchase::from_definition(obj)? {
                purchases.insert(name, buy);
            }
        }
        let mut hole_setups = BTreeMap::new();
        let mut setup_names = BTreeSet::new();
        for setup in &p.hole_setups {
            let name = id(setup)?;
            ensure!(
                setup_names.insert(name.to_ascii_lowercase()),
                "Duplicate hole setup {name}"
            );
            let subject = setup["ref"].as_str().context("Missing hole setup ref")?;
            ensure!(
                sheets.contains_key(subject),
                "Hole setup {name} references unknown definition {subject}"
            );
            let path = setup
                .get("occurrence")
                .map(|v| v.as_str().context("Invalid setup occurrence"))
                .transpose()?
                .unwrap_or(subject);
            if p.parts.iter().any(|part| part["id"] == subject) {
                ensure!(
                    path == subject,
                    "Unknown occurrence {path} in part {subject}"
                );
            } else {
                ensure!(
                    setup["occurrence"].is_string(),
                    "An assembly hole setup requires an explicit leaf occurrence"
                );
                let mut owner = subject;
                for segment in path.split('/') {
                    owner = p
                        .assemblies
                        .iter()
                        .find(|a| a["id"] == owner)
                        .and_then(|a| a["instances"].as_array())
                        .and_then(|it| it.iter().find(|i| i["id"] == segment))
                        .and_then(|i| i["ref"].as_str())
                        .with_context(|| format!("Unknown setup occurrence {path} in {subject}"))?;
                }
                ensure!(
                    p.parts.iter().any(|part| part["id"] == owner),
                    "Setup requires a leaf occurrence"
                );
            }
            let csv = format!("setups/{name}.csv");
            let pdf = format!("setups/{name}.pdf");
            required.insert(csv.clone());
            required.insert(pdf.clone());
            hole_setups.insert(name,json!({"ref":subject,"occurrence":path,"number":crate::hole_map::number(setup)?,"csv":csv,"pdf":pdf}));
        }
        let mut drawing_names = BTreeSet::new();
        for sheet in &p.drawings {
            let name = id(sheet)?;
            ensure!(
                drawing_names.insert(name.to_ascii_lowercase()),
                "Duplicate drawing {name}"
            );
            let subject = sheet["ref"].as_str().context("Missing drawing ref")?;
            sheets
                .get_mut(subject)
                .with_context(|| format!("Drawing {name} references unknown definition {subject}"))?
                .insert(name);
            for ext in ["pdf", "svg", "dxf"] {
                required.insert(format!("sheets/{name}.{ext}"));
            }
        }
        let roots: BTreeSet<_> = design_tree::roots(p)?.into_iter().collect();
        ensure!(!roots.is_empty(), "Project has no root definitions");
        if views {
            for root in &roots {
                required.insert(format!("views/{root}.html"));
            }
        }
        let internals = design_tree::vendor_internals(p, |n| purchases.contains_key(n))?;
        let mut orders = BTreeMap::new();
        let mut flats = BTreeMap::new();
        let mut tubes = BTreeSet::new();
        let mut bends = BTreeSet::new();
        for (part, _) in ordered_parts(&p.parts)? {
            let name = id(part)?;
            orders.insert(name, Quantities::from([(name, 1)]));
            if purchases.contains_key(name) || internals.contains(name) {
                continue;
            }
            let features = part
                .get("features")
                .map(|v| v.as_array().context("Part features must be an array"))
                .transpose()?
                .map(Vec::as_slice)
                .unwrap_or_default();
            if features.first().is_some_and(|f| f["op"] == "tube_member") {
                tubes.insert(name);
            }
            if features.first().is_some_and(|f| f["op"] == "bent_tube") {
                bends.insert(name);
                tubes.insert(name);
                required.insert(format!("bends/{name}.csv"));
                required.insert(format!("bends/{name}.json"));
            }
            if let Some(f) = features
                .iter()
                .find(|f| crate::sheet_metal::is_developable_feature(f))
            {
                let feature = f["id"].as_str().context("Missing sheet-metal feature id")?;
                let mapped = features.len() == 1 && part.get("source").is_none();
                flats.insert(name, (feature, mapped));
                if mapped {
                    required.insert(format!("flats/{name}.json"));
                    required.insert(format!("flats/{name}.dxf"));
                }
            }
        }
        let part_names: BTreeSet<_> = orders.keys().copied().collect();
        let mut assembly_ids = BTreeSet::new();
        let mut children = BTreeMap::new();
        let mut parents = BTreeMap::<&str, Vec<&str>>::new();
        let mut pending = BTreeMap::new();
        let mut ready = VecDeque::new();
        for asm in &p.assemblies {
            let name = id(asm)?;
            assembly_ids.insert(name);
            let mut refs = Vec::new();
            let mut dependencies = BTreeSet::new();
            let mut instances = BTreeSet::new();
            for child in asm["instances"]
                .as_array()
                .context("Missing assembly instances")?
            {
                let child_id = child["id"].as_str().context("Missing instance id")?;
                ensure!(
                    !child_id.trim().is_empty() && !child_id.contains('/'),
                    "Invalid instance id in {name}"
                );
                ensure!(
                    instances.insert(child_id),
                    "Duplicate instance {name}/{child_id}"
                );
                let key = child["ref"].as_str().context("Missing occurrence ref")?;
                ensure!(
                    sheets.contains_key(key),
                    "Assembly {name} references unknown definition {key}"
                );
                refs.push(key);
                if !part_names.contains(key) {
                    dependencies.insert(key);
                }
            }
            ensure!(!refs.is_empty(), "Assembly {name} has no instances");
            if dependencies.is_empty() {
                ready.push_back(name);
            }
            pending.insert(name, dependencies.len());
            for key in dependencies {
                parents.entry(key).or_default().push(name);
            }
            children.insert(name, refs);
        }
        // Aggregate quantities per definition once, including repeated subassemblies, without
        // constructing or expanding geometry from an untrusted manufacturing package.
        while let Some(name) = ready.pop_front() {
            let mut counts = Quantities::new();
            if purchases.contains_key(name) {
                counts.insert(name, 1);
            } else {
                for child in &children[name] {
                    for (&reference, &qty) in &orders[child] {
                        let count = counts.entry(reference).or_default();
                        *count = count.checked_add(qty).context("BOM quantity exceeds u64")?;
                    }
                }
            }
            orders.insert(name, counts);
            for parent in parents.get(name).into_iter().flatten() {
                let n = pending.get_mut(parent).unwrap();
                *n -= 1;
                if *n == 0 {
                    ready.push_back(parent);
                }
            }
        }
        ensure!(orders.len() == sheets.len(), "Cycle in assembly references");
        let mut cuts = BTreeMap::new();
        let mut bom_subjects = BTreeSet::new();
        for &name in &assembly_ids {
            if internals.contains(name) {
                continue;
            }
            bom_subjects.insert(name);
            let rows: Quantities = orders[name]
                .iter()
                .filter(|(r, _)| tubes.contains(**r))
                .map(|(&r, &q)| (r, q))
                .collect();
            if !rows.is_empty() {
                required.insert(format!("cuts/{name}.csv"));
                cuts.insert(name, rows);
            }
        }
        for &root in &roots {
            if purchases.contains_key(root) {
                bom_subjects.insert(root);
            }
        }
        for name in &bom_subjects {
            required.insert(format!("bom/{name}.csv"));
        }
        Ok(Self {
            required,
            roots,
            orders,
            bom_subjects,
            cuts,
            bends,
            sheets,
            purchases,
            assembly_ids,
            flats,
            internals,
            hole_setups,
        })
    }
    pub fn flat_declarations(&self) -> Value {
        self.flats
            .iter()
            .map(|(&name, &(feature, mapped))| {
                (
                    name,
                    if mapped {
                        json!({"exported":true,"feature":feature})
                    } else {
                        json!({"exported":false})
                    },
                )
            })
            .collect()
    }
}
