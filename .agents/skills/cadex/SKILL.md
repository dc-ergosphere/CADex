---
name: cadex
description: Design and revise parametric mechanical parts, assemblies and factory drawings with the CADex CLI. Use for editable CADex projects, engineering geometry checks and manufacturing packages.
---

# CADex

Start from the original bytes of a bundled design with `cadex example NAME --output PROJECT.json`. The result includes the source revision for a guarded edit. After a geometry change, `compare-material` writes rotatable before/after material regions and `surface-deviation` reports measurements between the trimmed boundaries. On issued drawings with inspection characteristics, `inspection-form` creates a PDF and a blank reading sheet tied to the exact drawing revision.

For a supplier part located by mounting faces and registers, use a geometry-backed `plane_axis` part datum and inspect the installed witnesses with `datum-report`. Use `threads` to inspect explicit thread designations and `check-report` on a `thread_interface` requirement to measure engagement and remaining depth. The editable `tooling-pallet` and `vacuum-fixture` examples exercise these operations. [Geometric datums](../../../docs/geometric-datums.md) · [Threaded interfaces](../../../docs/threads.md)

Inspect the 3D model as well as the shop sheets. Use `cadex view PROJECT OBJECT` for interactive review or `cadex capture PROJECT OBJECT preview.png --view iso --mode edges` to inspect pixels inside an agent session. Use a second orientation or isolate a nested occurrence when geometry is obscured. Export a self-contained interactive model with `cadex export PROJECT OBJECT model.html`. The manufacturing manifest lists packaged models in `views`.

Open **Dimensions** in a live or exported view to inspect drawing annotations in their model planes or measure the visible geometry. Cylindrical diameters, parallel-plane spacing and snapped vertices use the CAD geometry. A free point pick uses the display mesh. Add persistent dimensions to the project drawing.

Open **Section** to see internal fits, or append a physical plane such as `#section=y,-9,higher` to the viewer URL. The viewer cuts the displayed triangles, leaves through-bores open and limits selection to visible geometry. Use `cadex section` to measure the native solid or export section contours.

Use the installed `cadex` executable, or the workspace build under `target/release` or `target/debug`. The editable source is a `cadex/1` JSON document in millimetres. Check the process exit code and the JSON envelope's `ok` field. Read the payload from `result` or the failure from `error`. `cadex catalog` lists the accepted edit and part-feature inputs with executable examples. `cadex guide --help` lists the bundled reference topics. `cadex example <name>` returns a complete working project in `result`.

For a drilling fixture, author a `hole_setups` datum and inspect it with `hole-map`. A shop drawing can cite its setup mark. Use `drawing-book --include-setups` to append the coordinate charts. For formed stock, `flat` develops strip and flanged-tray blanks, and `bend-schedule` reports feed lengths, bends and intervening rolls for round tube. The `drill-block`, `instrument-enclosure` and `water-loop` examples include actual shop drawings. [Machining setups](../../../docs/machining.md) · [Flanged enclosures](../../../docs/flanged-trays.md) · [Tube bending](../../../docs/tube-routing.md)

For a project with several sizes, `cadex configurations PROJECT --validate` rebuilds every named variant. Use `compare-configurations PROJECT BEFORE AFTER` to see which solids, placements, purchasing items and prints change. `configure` creates an editable standalone variant. `package-family` issues all members from the same source revision, and `verify-family --manufacturing` checks the resulting shop packages. [Design family commands](../../../docs/configurations.md)

Use `inspect` to read an existing design and its revision. `cadex tree PROJECT ID` reports an object's effective parameters, feature order, datum frames, and dependent models, drawings and checks. Assemblies also list installed occurrence paths. Express the dimensions the user expects to change as parameters. Place shared dimensions under project `parameters` so mating parts can change together. Reference them in features, datum frames and drawing anchors. A drawing coordinate can use `{"expr":"width-margin"}`. Give independently manufactured pieces separate part definitions and use occurrences for repeated hardware.

For a new design, `cadex init PROJECT` creates the file. Put the edit operations in a JSON array and submit it through `cadex apply PROJECT EDITS.json --preview`. Pass `-` for the edits argument to read the array from stdin. The preview rebuilds solids, runs checks and lays out the drawings. Review the measurements and commit the same batch with `cadex apply PROJECT EDITS.json --revision SHA256` using the source revision from inspection or preview. `cadex history PROJECT` lists previous saved versions.

Choose a check that tests the design intent. For example, a hole revision can be checked against the measured cylindrical faces, a fit against occurrence-to-occurrence `clearance`, and a mechanism against `sweep` at the relevant poses. A sampled motion result applies to the reported poses. A clicked point from the live viewer can be resolved against the current solid using `surface` and its occurrence path.

Use `cadex section PROJECT OBJECT --point X Y Z --normal NX NY NZ --dxf section.dxf` to measure material on an arbitrary plane through the installed geometry. Its union area removes overlapping material, and each occurrence has a separate contact classification. See `cadex guide inspection` for the plane frame, hole loops and curve accuracy.

For a one-dimensional manufactured fit, define a `tolerance_stack_mm` check with explicit source deviations. Give separate physical components independent source IDs and reuse an ID for an explicitly shared dimension or setup error. Measure component spans with a pair of part-local face witnesses. Inspect both worst cases with `check-report`. See the axial endplay example in `cadex guide inspection`.

For a minimum gap through the travel of one physical slider, use a named `travel_clearance_mm` check and inspect its outcome with `cadex check-report PROJECT ID`. Read `guide assemblies` for the supported motion, evaluation budget and witness points. Failed previews return the proposed requirement evidence in the JSON envelope's `check` field.

Inspect installed journal and housing alignment with `cadex axes`. Pick the actual cylindrical faces in each part's local coordinates. For coaxiality, check both `axis_angle_deg` and `axis_offset_mm`. The inspection guide defines the station offset for tilted axes and shows how to keep witness points tied to the model dimensions.

Use `cadex compare BEFORE AFTER [--object ID]` to review a revision against its previous project or history snapshot. Inspect material changes, moved occurrence paths, ordering rows and the changed SVG shop sheets. An object-specific report can show a purchased part keeping its B-rep and order number as its installation moves.

For manufacturing handoff, include material, finish, functional tolerances and feature dimensions when specified. Use measured bore callouts, section views, exploded assembly sheets and cut lists where they communicate how the design is made. Open each rendered sheet at its intended print size and check that geometry, dimension text and leaders are legible after revisions. On a turned part, explicit diameter and axial dimensions can replace repeated overall widths by setting `overall_dimensions:false`. Record unresolved engineering choices in the response to the designer. `cadex package PROJECT OUTPUT` writes the editable source, STEP, drawings and applicable fabrication files to a new directory. The manifest identifies the source revision and drawing coverage. Use `cadex inspect-step OUTPUT/models/ID.step` to compare exported solid count, overall dimensions and volume with the design requirements.

Use `cadex drawing-book PROJECT OUTPUT.pdf` for an ordered vector factory book. Repeat `--sheet ID` when the shop needs a subset in a particular order. The result maps physical page numbers to drawing IDs, printed marks, revisions and paper sizes.
