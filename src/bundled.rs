use anyhow::{Context, Result};
use clap::builder::PossibleValuesParser;

type Catalog = &'static [(&'static str, &'static str)];

pub const EXAMPLES: Catalog = &[
    (
        "rack-carriage",
        include_str!("../examples/rack-carriage.json"),
    ),
    (
        "rotary-index-fixture",
        include_str!("../examples/rotary-index-fixture.json"),
    ),
    (
        "inspection-vise",
        include_str!("../examples/inspection-vise.json"),
    ),
    (
        "curved-linkage",
        include_str!("../examples/curved-linkage.json"),
    ),
    ("plate", include_str!("../examples/plate.json")),
    ("fixture", include_str!("../examples/fixture.json")),
    (
        "rotary-slide",
        include_str!("../examples/rotary_slide.json"),
    ),
    (
        "sheet-bracket",
        include_str!("../examples/sheet-bracket.json"),
    ),
    (
        "welded-frame",
        include_str!("../examples/welded_frame.json"),
    ),
    ("four-bar", include_str!("../examples/four-bar.json")),
    ("gear-train", include_str!("../examples/gear_train.json")),
    ("conveyor", include_str!("../examples/conveyor.json")),
    (
        "axial-endplay",
        include_str!("../examples/axial_endplay.json"),
    ),
    ("xy-stage", include_str!("../examples/xy-stage.json")),
    (
        "xy-stage-threaded",
        include_str!("../examples/xy-stage-threaded.json"),
    ),
    ("drill-block", include_str!("../examples/drill-block.json")),
    (
        "instrument-enclosure",
        include_str!("../examples/instrument-enclosure.json"),
    ),
    ("water-loop", include_str!("../examples/water-loop.json")),
    (
        "vacuum-fixture",
        include_str!("../examples/vacuum-fixture.json"),
    ),
    (
        "tooling-pallet",
        include_str!("../examples/tooling-pallet.json"),
    ),
];
pub const GUIDES: Catalog = &[
    ("rack-carriage", include_str!("../docs/rack-carriage.md")),
    (
        "rotary-clearance",
        include_str!("../docs/rotary-clearance.md"),
    ),
    (
        "inspection-vise",
        include_str!("../docs/inspection-vise.md"),
    ),
    (
        "curved-sketches",
        include_str!("../docs/curved-sketches.md"),
    ),
    ("overview", include_str!("../README.md")),
    ("configurations", include_str!("../docs/configurations.md")),
    (
        "geometric-datums",
        include_str!("../docs/geometric-datums.md"),
    ),
    ("parts", include_str!("../docs/parts.md")),
    ("assemblies", include_str!("../docs/assemblies.md")),
    ("drawings", include_str!("../docs/drawings.md")),
    ("fabrication", include_str!("../docs/fabrication.md")),
    ("machining", include_str!("../docs/machining.md")),
    ("hole-position", include_str!("../docs/hole-position.md")),
    ("threads", include_str!("../docs/threads.md")),
    ("first-article", include_str!("../docs/first-article.md")),
    ("flanged-trays", include_str!("../docs/flanged-trays.md")),
    ("tube-routing", include_str!("../docs/tube-routing.md")),
    ("gears", include_str!("../docs/gears.md")),
    ("conveyor", include_str!("../docs/conveyor.md")),
    ("xy-stage", include_str!("../docs/xy-stage.md")),
    ("inspection", include_str!("../docs/inspection.md")),
    ("step", include_str!("../docs/step.md")),
    ("viewer", include_str!("../docs/viewer.md")),
    ("verification", include_str!("../docs/verification.md")),
];

pub fn names(catalog: Catalog) -> PossibleValuesParser {
    PossibleValuesParser::new(catalog.iter().map(|(key, _)| *key))
}

pub fn get(catalog: Catalog, name: &str) -> Result<&'static str> {
    catalog
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, text)| *text)
        .with_context(|| format!("Unknown catalog entry {name}"))
}
