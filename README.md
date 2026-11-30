# CADex

CADex is a Rust CLI for building editable mechanical parts, mating them into assemblies and generating engineering drawings. A project is a JSON document in millimetres. The CLI rebuilds its boundary-representation solids with Open CASCADE through the Rust crate `cadrum`. The model editor, sketch solver, assembly system, drawing generator and CLI run as native Rust code. A small C++ binding calls the kernel's topology checker and distance routines. The interactive 3D viewer uses browser JavaScript bundled into the executable. Its camera controls, lighting and WebGL rendering adapt the ATK Mesh visualiser. A native Rust renderer also generates PNG captures for an agent to inspect.

Use named configurations to issue several sizes from one editable master. The tooling pallet and threaded fixture examples bind installed mates and machining requirements to measured solid geometry. A service drawing can also drive an exploded 3D inspection view. [Design families](docs/configurations.md) ? [Measured datums](docs/geometric-datums.md) ? [Threaded interfaces](docs/threads.md)

## Build and try it

To start from a bundled design with its original numeric literals and source revision, run `cadex example inspection-vise --output vise.json`. The command writes a new editable project and returns its SHA-256. `cadex example inspection-vise` returns the project in the usual JSON response.

For revision review, `compare-material` writes the added and removed solid regions as STEP and as a rotatable 3D comparison. `surface-deviation` measures fine differences between the two trimmed boundaries in both directions. To record physical measurements against a specific drawing issue, use `inspection-form` and `inspection-report`. [Revision inspection](docs/inspection.md) · [First-article inspection](docs/first-article.md)

For the Windows x86-64 release, extract the ZIP and run `.\cadex.exe --help` from its directory. To build from source, use a Rust toolchain and the MSVC C++ build tools. The first build downloads the kernel package.

The Windows binary uses the Microsoft Visual C++ x64 runtime. Run `scripts/package-windows.ps1` to build and smoke-test a portable release archive. A packaged executable includes the command guides. The distribution also includes the CADex agent skill. [Agent skill](.agents/skills/cadex/SKILL.md)

For an end-to-end demo, open `examples/xy-stage-threaded.json` in the viewer. The editable X/Y stage shows the installed screw drives, dimensions and motion. The stage guide covers the assembly and its manufacturing package. [X/Y stage](docs/xy-stage.md) · [Release notes](CHANGELOG.md)

Build release artifacts from a clean checkout. The portable packager copies its documentation, examples and test fixtures from tracked release paths. Local work belongs in `inputs/`, `projects/` and `out/`, which Git ignores.

```powershell
cargo build --locked
cargo test --locked
$cadex = ".\target\debug\cadex.exe"
& $cadex validate examples/fixture.json
& $cadex measure examples/fixture.json locator_pin
& $cadex bom examples/fixture.json inspection_fixture
& $cadex export examples/fixture.json inspection_fixture out/fixture.html
& $cadex package examples/fixture.json out/fixture-package
& $cadex verify-package out/fixture-package --manufacturing
```

Run `cadex view examples/fixture.json` to open the inspection fixture in the interactive 3D viewer. Orbit, pan, zoom, switch between shaded and wireframe views, or isolate an occurrence. Overall dimensions follow the visible model. Open **Dimensions** to show a drawing sheet on the 3D model, measure between points, check a diameter or inspect the spacing between parallel faces. An agent can read a surface pick at `/selection` and resolve it with `cadex surface`. The view refreshes as the project changes. Exported and packaged HTML views also support offline measurement. `cadex capture` produces a shaded or wireframe PNG directly from the model. [Viewer and capture guide](docs/viewer.md)

The package contains located STEP solids, PDF, SVG and DXF drawing sheets, assembly BOMs, the editable project, design-check results and SHA-256 hashes. Eligible formed parts also receive a full-size flat DXF and bend schedule. Assemblies of structural tube receive cut lists. A sheet DXF uses paper millimetres at the drawing scale. Use the flat DXF for the developed blank. Choose a new output directory for each package revision. Each STEP export goes through a read-back check of topology, solid count, volume and bounds.

Use `verify-package` on a received package to check its source revision and output hashes. Add `--manufacturing` to compare its drawings, BOMs, flats and tube cut schedules with the installed parts. [Verification guide](docs/verification.md)

## Revise a part from the CLI

```powershell
Copy-Item examples/plate.json work-plate.json
& $cadex inspect work-plate.json
& $cadex apply work-plate.json examples/widen-plate.json --preview
& $cadex apply work-plate.json examples/widen-plate.json
& $cadex export work-plate.json plate_detail out/plate.pdf
```

This batch changes the plate from 100 × 60 × 8 mm to 140 × 60 × 12 mm. The feature expressions retain the 10 mm offset of each hole centre from the two adjacent edges. The bore table is measured again from the rebuilt solid.

Successful commands return `{"ok":true,"result":...}`. Domain errors return `{"ok":false,"error":"..."}` and a nonzero exit code. Use `--help` for CLI syntax. An edit batch can come from a file or standard input with `-`. For concurrent edits pass the `--revision` returned by `inspect`. A batch rebuilds the model, checks assertions and renders the sheets before replacing the project atomically. Preview returns the proposed measurements and leaves the saved revision available for the commit.

Use `cadex catalog` for executable examples of the batch operations and part features. `cadex tree PROJECT [ID]` shows features, assembly references, affected drawings and design checks. [Inspecting a design](docs/inspection.md)

Successful writes keep the previous bytes next to the project in `<project>.cadex-history`. Use `history PROJECT` to list snapshots and `restore PROJECT SNAPSHOT --preview` to check a saved design. Restoring verifies the snapshot checksum, rebuilds the geometry and sheets, then saves that exact revision. The command also works when a hand edit has left the working file unreadable.

| Batch operation | Input |
|---|---|
| `put` | `kind` and complete `item` with an ID. Adds or replaces a part, assembly, drawing or check. |
| `remove` | `kind` and `id`. Remaining references must resolve when the entire batch has run. |
| `parameter.define`, `parameter.set`, `parameter.remove` | Parameter `name` and optional `part` or `assembly` scope. Omit scope for a shared project dimension. Supply `value` for define/set. |
| `feature.append`, `feature.insert` | `part` and complete `feature`. Insert also takes the `before` feature ID. |
| `feature.replace`, `feature.remove` | `part` and feature `id`. Replace also takes the complete new `feature`. |
| `material.put`, `material.remove` | Catalogue key `name`. Put takes a `material` with `name` and `density_kg_m3`. Assign a part's `material_id` to calculate mass, centre of gravity and inertia. |

## Model, assemble and detail

- Revise a benchtop conveyor from belt width through installed bearing positions, welded frame, folded tray and manufacturing sheets. Inspect each journal and certify the four take-up screw clearances across the full adjustment. [Conveyor guide](docs/conveyor.md)
- Build a manual X–Y instrument stage, extend X travel from 60 to 110 mm and inspect the top mounting holes at the travel corners. [Stage guide](docs/xy-stage.md)
- Model stock, pockets, hole patterns, shells, turned profiles, sweeps and lofts. Solve dimensional and geometric sketch constraints and inspect the remaining degrees of freedom. [Part modeling reference](docs/parts.md)
- Assemble nested subassemblies using named datum frames. Use `interference` to find overlapping occurrence pairs and their intersection volumes. The rotary-slide example has a rotary arm, a linear carriage and a stop. The command below checks five poses, including one that contacts the stop. [Rotary slide model](examples/rotary_slide.json)
- Define a drawing's subject, sheet size, material, finish, tolerances, dimensions, callouts and notes. Use an expression such as `{"expr":"width-margin"}` in a coordinate field to keep a drawing anchor attached across revisions. Generate a measured bore table and a section through a counterbore. [Inspection fixture with five sheets](examples/fixture.json)
- Use `import-step PROJECT ID FILE` to embed a vendor part or assembly. The importer recovers supported product trees, repeated parts and rigid placements. When it falls back to located bodies, its JSON result explains why. New features can machine an imported part. [STEP interchange](docs/step.md)
- Use `export-motion PROJECT ASSEMBLY DIRECTORY --target ap242` for a single STEP file carrying the mechanism and its geometry. Use `--target inventor` for a geometry STEP and an external iLogic rule that builds native drive relationships. [Motion handoff](docs/step.md#exchange-a-moving-assembly)
- Develop bent-strip brackets with straight flanges, positive and negative bends, explicit K-factors and punched holes. `flat` returns the blank length and bend positions. [Sheet-metal example](examples/sheet-bracket.json)
- Build a welded machine frame from rectangular tube. Changing its footprint regenerates the hollow members, fit, stock lengths, cut lists and weld sheets. [Fabrication reference](docs/fabrication.md)
- Measure surface clearance, interference volume, mass and inertia. `clearance` accepts two occurrence paths from an assembly and returns witness points in world coordinates. [Assembly reference](docs/assemblies.md)
- Create section and detail views, bore tables, datum references, geometric tolerances, numbered balloons and exploded assembly sheets. [Drawing reference](docs/drawings.md)
- Build a two-stage involute gear train and check the clearance at different mesh phases. [Gear geometry and qualification](docs/gears.md)
- Drive a planar four-bar linkage from a crank-angle parameter and inspect closure at each pose. [Four-bar example](examples/four-bar.json)
- Export a planar face at full size with `profile PROJECT OBJECT OUTPUT.dxf --point X Y Z`. Choose an interior point on the face. Use `--normal X Y Z` to disambiguate a shared edge and `--x-axis X Y Z` to orient the output. The JSON result gives the world-space drawing frame, measured face area, DXF area and number of faceted edges. Recognized circular cuts, including cylindrical bores and countersink mouths, retain exact circles or circular arcs. Other curves use `--chord-tolerance` in millimetres.
- Export an assembly STEP with named products, repeated instances and nested local placements. The fixture export stores four distinct part definitions and positions five physical components. A separate FreeCAD import recovered the nested product tree.

```powershell
& $cadex sweep examples/rotary_slide.json rotary_slide angle --start 0 --end 180 --steps 4
```

## Qualification

The qualification cases cover machined and turned parts, formed sheet, welded tube, moving assemblies and detail drawings. Drawing tolerances, material intent, functional fits and process notes are design inputs. [Qualification record](docs/qualification.md)

| Release evidence | How to evaluate it |
|---|---|
| Design revision | A second CLI process revises a saved part without the authoring session. Measure regenerated features and reopened STEP solids. |
| Assembly behavior | Verify placements, BOM counts, moving clearances and deliberately injected collisions. Discrete pose checks report the sampling interval. |
| Factory information | Check dimension origins, hole depth and fits, section cuts, assembly identification, physical print scale and graphics against the source part. Independently render PDFs. |
| Breadth | Exercise multiple unrelated designs, including machining, formed sheet, mechanisms and purchased components. Record which operations and manufacturing details each case actually demonstrates. |
| Release qualification | Exercise installation, malformed edits, concurrent revisions, interchange and performance on representative assemblies. Preserve reproducible cases for every defect found during review. |

Drawing silhouettes use tessellation, the sketch constraint solver works in a plane, and motion studies sample prescribed poses. Each drawing definition describes one sheet. Vendor feature histories and product manufacturing information (PMI) require separate authoring. The tested designs establish coverage for the processes and geometries above. Load ratings, material selection and functional tolerances require engineering decisions for the intended service.

## License

CADex is distributed under the [MIT License](LICENSE). The adapted ATK Mesh viewer and the Open CASCADE kernel carry their own notices. [ATK Mesh notice](third-party/atk-mesh-LICENSE.txt) · [Open CASCADE provenance](native/README.md)
