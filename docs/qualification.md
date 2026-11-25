# Qualification record

CADex uses separate checks for geometric integrity, design intent, interchange and shop-sheet output. This record tracks the iterations leading to the Windows x86-64 1.0 release.

## Design revisions

| Case | Revision or fault | Independent check |
|---|---|---|
| Mounting plate | Change width from 100 to 140 mm and thickness from 8 to 12 mm | Reopen STEP, compare volume with the rectangular blank less four cylinders, inspect all four cylinder axes, and regenerate the drawing. |
| Inspection fixture | Increase base thickness, then deliberately oversize a locator pin | Check seated components, changed nested placement, BOM counts and quantified overlaps. Export four part sheets and an installation sheet. |
| Rotary slide | Rotate the arm through 180° with the carriage at two positions | At the home carriage position both endpoints clear the stop. The 90° sample intersects it by 48π mm³. Translating the carriage clears the selected poses. |
| Folded bracket | Revise the sheet gauge | Independently calculate bend allowances. Reopen DXF, compare cut outline, punched circles and bend positions. Self-crossing folds are an error. |
| Welded frame | Change 600 × 400 × 250 mm to 720 × 460 × 250 mm | Twelve pieces and sixteen seated joints in both configurations. Total cut length changes from 4,280 to 5,000 mm and nominal material mass from 13.4543 to 15.8893 kg. Stock totals exclude kerf and weld deposit. |
| Aggregate mass | Combine two rectangular bodies with different densities and an offset | Compare centre and inertia against the analytical mass-weighted centroid and parallel-axis theorem. |
| Four-bar linkage | Drive six crank positions between 0° and 120°, then request an unreachable position | Compare the moving pivot against a separate cosine-law construction. Worst measured closure residual was under 0.000000000001 mm. The unreachable pose failed the geometric calculation. |
| Compound gear train | Index a 4:1 two-stage transmission and revise its backlash | Check tooth counts, base and tip diameters, running clearance and a deliberately colliding mesh phase. The gear drawing regenerates its circular thickness from the edited source. |
| Guide wheel and sleeve | Author a new mechanism through the CLI and grow the wheel from 60 × 16 mm to 72 × 20 mm | A second agent followed the bundled guides. The sleeve length changed from 15.8 to 19.8 mm. Both revisions retained 0.0100 mm radial clearance with zero overlap. All six reopened part and assembly STEP files matched independently calculated volume and bounds. Three PDF sheets went through visual review and revision. |

## External STEP read-back

CADex wrote fifteen STEP files spanning the fixture, rotary slide at two poses, and formed bracket. A separate FreeCAD 1.0 installation using OCCT 7.8.1 imported the files and checked each body, including boolean-operation checks. All 24 solid occurrences were closed and valid. All 53 cylindrical faces matched. Worst observed differences between readers were 0.000000151 mm for positioned bounds and 0.000000000252 mm³ for volume. Both readers use Open CASCADE, with different versions and bindings.

A later assembly export added AP214 product definitions and local instance placements. FreeCAD recovered the inspection fixture's four root children, the two components in the nested nest, and five solid occurrences with combined volume 85,914.235920 mm³. The two pins reference one product definition in the STEP file.

Imports of two externally generated assemblies recovered a shared bar, a repeated subassembly and all four expected world-space centres in both AP203 and AP214. A CLI exchange of the gear train recovered three instances of the same journal. [Exchange cases and coordinates](step.md)

## Defects exercised during development

- A hidden-line algorithm dashed one visible silhouette on a turned pin. Regression tests check both sides and ensure that a counterbore on the underside has a hidden rim in the top view.
- A self-intersecting pipe sweep retained positive volume. The native kernel check rejects it during feature construction and when supplied as an imported base.
- An invalid drawing or invalid solid in an edit batch must preserve the previous project. Release tests exercise preview, failed revision, simultaneous writes against the same revision and package regeneration into an occupied destination.
- Poppler rasterization checks the engineering PDFs independently of their writer. Sheet checks also reopen DXF geometry and verify on-paper dimensions. A regenerated bore leader follows the changed cylinder diameter and depth.
- Full-size profile DXF checks reopen the cut boundary, compare four hole circles and an obround's two arc bulges with known geometry, and exercise vertical and oblique selection planes. An inclined bore produces an ellipse approximated by chords. A countersink mouth retains an analytic circle.
- A near-zero cone tip triggered an upstream constructor abort. The replacement uses a checked revolved section. A subprocess test requires a structured error for the pathological input and verifies that pointed and truncated cones remain valid.
- An independent Chromium session exercised rendering, pointer selection, resolution of a clicked point against the native solid, and automatic model refresh after a width edit. Run `node --experimental-websocket tests/browser.mjs` with Node 20 and Chrome installed. Set `CADEX_EXE` and `BROWSER_EXE` to select executables.

The 1.0.1 viewer was exercised in Chrome with both WebGL2 and the Canvas 2D software renderer. An exported fixture opened directly from disk with browser networking disabled. The tests drove orbit, pan, zoom, fit, shading and wireframe, then hid the disc to expose the pocket. A 64 × 40 pixel drag translated the image by that exact amount. Fit restored the original capture. A pick on an isolated pin in perspective resolved to its cylindrical CAD face within 0.0007 mm. A separate PNG read-back test checks a native Rust top view against the expected image coordinates of four real through holes.

A gear-train capture exposed a face-identity error where patterned teeth shared the kernel's underlying face pointer across distinct placements. The corrected scene retains all 687 placed faces across seven components, 55,958 triangles and 1,995 topological edges. In Chrome, a pick on an isolated input gear resolved to tooth flank 85 within 0.0022 mm of the native surface. Browser checks can be repeated with `CADEX_VIEWER_RENDERER=webgl2` or `canvas2d`. Set `CADEX_SCREENSHOTS` to keep the images and measurements.

The dimension tests exercise the fixture's repeated pins, a drilled plate, and a nested STEP assembly. They check that a drawing tolerance follows the selected pin, a picked stem measures Ø5.98 mm, opposite plate faces measure 8 mm apart, and two snapped vertices measure 100 mm apart. Changing the plate width to 140 mm refreshes the overall dimension and clears measurements from the earlier revision. Imported components can be measured with no drawing sheets. The same browser checks run against WebGL2 and Canvas 2D.

## Project and CLI integrity

The CLI checks revision hashes against the exact source bytes. A package preserves those bytes in `design.json`, including any UTF-8 BOM, so its SHA-256 matches `manifest.source_revision`. A packaged design can be inspected and edited against the revision recorded in its manifest.

Release tests cover these failure paths through the executable and the live viewer.

- Duplicate keys in project and command JSON fail before editing. This includes equivalent escaped key names in nested objects. Large integer values retain their original numeric type.
- Two CLI writers starting from one revision produce one successful commit. Failed batches, invalid dimensions and invalid final drawings preserve the prior project or export. A late drawing error during packaging leaves the destination unpublished.
- A viewer refresh detects changed bytes with identical file size and modification time. A bad edit keeps the last good 3D model on screen, reports the error and clears its selection. A new pick must match the displayed part, occurrence, face ordinal and surface point within the display tessellation tolerance.
- Argument errors and execution failures return a JSON error and a nonzero exit code. Help and version requests print ordinary CLI text.

The project lock coordinates CADex writers. Direct edits by external programs bypass that lock. CADex checks the source hash again immediately before replacing a project. Applications that write a shared project should use the edit API and its expected revision.

An optimized 32 × 32 panel test placed 1,024 occurrences of one part and checked the BOM, zero collisions and 204,800 mm³ total volume. On the qualification machine the model built in 0.22 s, the drawing generated and validated in 2.50 s, and STEP export plus read-back took 0.59 s. The 749,766-byte STEP file reopened with all 1,024 solids. Run `cargo test --release --test scale -- --ignored --nocapture` to repeat this case.

A clean Windows build in an isolated NTFS target with no preinstalled SDK fetched the native dependency and validated the fixture, welded frame, folded sheet and four-bar examples. Cargo also verified the source archive on Windows using an existing Open CASCADE SDK and an exFAT build directory. The archive includes the native bridge, pinned bridge headers, browser viewer and modelling examples. Generated factory packages and workspace lock files are excluded. Pinned headers extract without requesting Unix epoch timestamps, which exFAT cannot represent.

## Coverage limits

Motion sweeps inspect discrete poses. Drawing silhouettes are tessellated while model measurements and STEP use the native solid. The sheet-metal flat development covers straight constant-width strips with supported bend and punch definitions. Tube cut lists cover the documented section and saw-cut conventions. Thread and geometric-tolerance annotations convey design requirements. CADex does not certify manufacturing process capability or structural performance.
