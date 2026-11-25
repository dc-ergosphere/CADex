# Qualification record

CADex uses separate checks for geometric integrity, design intent, interchange and shop-sheet output. This record includes the original Windows x86-64 release and subsequent design qualifications.

## Rack gearing and measured hole position, CADex 1.8.0

The rack carriage exercises a finite straight rack, a spur pinion and a sliding carrier. A module change revises the mating geometry and its printed cutting data. The qualification reopens the installed STEP at multiple mesh phases and checks the actual solid clearances, contact geometry and issued factory sheets.

Planar hole-position inspection compares observed centres with an authored machining setup on the solid. The drill fixture exercises an inclined installation and a separate measured coordinate frame. The supplied inspection records are simulated. The checks include a missing reading, an excessive diametrical deviation and a stale setup revision.

The exchange regression places a body one million millimetres from its definition origin, applies signed angular revisions, writes a named STEP assembly and reimports it. The geometric datum tests use a 0.0000004° bore inclination to verify that the measured angle lies between distinct rejection and acceptance thresholds. [STEP exchange](step.md) · [Geometric datums](geometric-datums.md)

## Design revision and inspection, CADex 1.7.0

The adjustable inspection vise has nine BOM lines and eighteen installed pieces. The two issued jaw openings are members of one family. A guarded slide-insert revision retained the screw and bench interfaces. FreeCAD deep-checked 108 installed solids across six poses and revisions. The tolerance stack gives 0.225 to 0.375 mm of axial endplay. The lead screw retained 16.5 mm of full-thread engagement over the tested stroke. [Inspection vise, measurements and shop sheets](inspection-vise.md)

The unequal-radius linkage plate rebuilds from tangent lines and circular arcs. Increasing the bearing pitch from 72 to 96 mm retained its constrained slot and both outer transitions. A separate reader measured tangency on the delivered STEP contours. [Editable curved sketches](curved-sketches.md) · [Linkage qualification](curved-linkage-qualification.md)

The revision comparator exports the material added, removed and retained by an edit. Moving a four-hole drilling pattern by 3.25 mm preserved overall part volume while replacing approximately 1,183 mm³ of material on each side. FreeCAD checked each connected region, its volume, mass centroid and the classification of 4,500 points per coordinate system. For close surfaces, the bidirectional distance command also reports the actual sampled witnesses. [Revision inspection](inspection.md)

The first-article fixture links measured hole and projected span characteristics to the drawing issue. Two revised forms were independently read back from the PDF. Checks covered exact decimal limits, stale or altered records, missing readings and replay against the archived project. The supplied measurements are synthetic. [First-article inspection](first-article.md)

## Configured mechanisms and installed interfaces, CADex 1.6.0

The conveyor and XY stage each have an editable master with two named sizes. Each issued member carries a standalone project, physical bill of materials, STEP files, vector drawings and interactive views. A guarded materialisation reproduced the issued project bytes. Replacing one real print with the other size's print made that member fail the family audit. [Named configurations](configurations.md)

The reversible tooling pallet locates an imported supplier part from its mounting plane and cylindrical seats. In the changed supplier STEP, the selected underside moved 2.25 mm and the two register diameters changed. FreeCAD measured 0.020 mm nominal radial pin clearance and 6 mm of exposed locating length at both index settings. Reordering the STEP faces and adding an unrelated hole preserved the selected datum. [Tooling pallet and independent readback](geometric-datums-qualification.md)

The two clamp screws in the vacuum fixture have opposite hands and the same nominal diameter. Changing the shoe thickness from 8 to 10 mm reduced full-thread engagement from 9.5 to 7.5 mm. The factory sheets and hole chart distinguish the two hands. The geometry uses a smooth tap-drill bore and major-diameter stud. Hand and pitch are specified machining requirements. [Threaded interfaces](threads.md)

The service-view test covered the two fixture disassembly drawings and the XY stage. A 50% disc lift placed its balloon 11 mm above the installed anchor. The two guide-withdrawal balloon leaders on sheet IF-S02 agreed with the corresponding native model anchors within 0.001 mm in the drawing plane. WebGL2 and Canvas2D both retained installed and displayed coordinates when picking displaced faces. [Exploded inspection](viewer.md)

## Machining setups and formed components, CADex 1.5.0

Three designs exercise the connection between the installed 3D geometry and the instructions used to manufacture it.

| Design and change | Independent measurements |
|---|---|
| Drilling fixture, move the hole pattern 3.25 mm | FreeCAD opened the definition and a 30° installed copy in both revisions. Comparing 44 circular rims and 480 material probes gave a maximum combined rim position and diameter discrepancy of 0.000000014 mm. Four PDF charts retained the machine zero, right-handed coordinates, stages and cross-references. The smallest measured label-to-rim clearance was 1.42 mm on paper. [Hole setup charts](machining.md) |
| Instrument enclosure, increase depth from 100 to 125 mm | Each assembly had 14 solids. Across both sizes a separate STEP reader checked 32 inside and outside bend cylinders, and the formed rims of 38 pierced openings matched the flat drawings. Both blanks grew 25.00 mm and the lid retained 0.80 mm nominal clearance. Physical bend tooling and clinch installation require a first article. [Enclosure forming and flat development](flanged-trays.md) |
| Water-circulation fixture, increase stand spacing from 240 to 300 mm | Both five-bend tubes gained 60.00 mm of straight stock. FreeCAD checked the 12 installed solid occurrences per size, annular tube ends, straight runs, toroidal bends and 12 mm socket engagements. Nine A3 pages per size matched their individual sheets. [Fixture measurements and bend schedules](tube-routing-qualification.md) |

## Instrument-stage change order and dimensional stack, CADex 1.4.0

An independent agent used the CLI to extend the manual X–Y stage from 60 to 110 mm of X travel. It checked the original bench mounting pattern, the 25 mm square payload interface, the M6 × 1 screw leads and the 40 mm Y travel on the issued model. A separate STEP reader inspected all 22 solids at five operating positions. The revised 13-sheet book exposed a 66 mm dimension label crossing two housing outlines. A guarded change to its line position cleared both outlines on the independently issued drawing. [Mechanical design and physical commissioning checks](xy-stage.md)

The bundled stage now uses adaptive placement for this dimension. A PDF reader measured its printed glyph bounds at every 5 mm of X stroke from 60 through 110 mm. All eleven drawings kept the dimension text clear of vector lines. In the fixed-position X110 control, the outline crossings were at 197.1 and 207.1 mm on the page. With adaptive placement the text occupied X = 176.100–193.863 mm. The dimension continued to measure 66.00 mm with an authored ±0.05 mm tolerance. [Dimension placement](drawings.md)

For the roller-endplay project, FreeCAD read the installed plane separations of 30.30, 28.00, 1.00 and 1.00 mm. Independently enumerating 16 tolerance corners gave a nominal 0.30 mm and extrema of 0.21 and 0.40 mm, within the specified 0.20–0.42 mm. Lengthening the roller by 0.05 mm failed the minimum-endplay requirement and preserved the original guarded revision. [Tolerance stack analysis](inspection.md)

## Material sections through existing shelves, CADex 1.4.0

An XZ stepped profile extruded 10 mm in Y exposes an existing shelf at Z = 4 mm. The nominal interior there is 100 mm². The former browser trace painted another 100 mm² of the exposed shelf in one orientation. The revised browser intersects the traces on both sides of the plane. An inverted part measured the same 100 mm². Drilling and side-slotting the fixture reduced its exact area to 90.858407 mm² per occurrence. Browser triangles enclosed 90.860282 mm². Both original shelf faces remained selectable, and the through-hole and slot remained open in WebGL2 and Canvas 2D.

The native capture and drawing hatches use the analytic interior regions. Tests sampled the RGB pixels of each side of the shelf and checked the exact hatch boundary. Two stacked bodies that meet at the plane exposed zero new material. The direct supplier holder at Y = 8.5 mm and both conveyor widths at Y = −9 mm gave the same per-occurrence areas in `capture --section` and `section`. [3D views and captures](viewer.md)

## Direct supplier STEP repair, CADex 1.3.0

The original SolidWorks union holder failed strict import. With a 0.001 mm numerical edge-deviation limit, CADex corrected 12 face-parameter relations and rebuilt four edges along intersecting cylinders. It preserved all 20 cylindrical and 17 planar faces, 95 edges and 60 vertices. The reported upper bound on paired spatial edges after serialization was 0.000873738 mm. A 0.0008 mm limit rejected the same input. In a separate trimmed-face comparison, 7,321 samples in each direction gave maximum distances of 0.000873101 mm from source to repaired and 0.000132119 mm in reverse. The original file and checked copy retain distinct SHA-256 digests. [STEP repair commands and evidence](step.md)

FreeCAD 1.0 with OCCT 7.8.1 caught four tangent discontinuities in an early repair. The shipped correction constructs continuous tangents along those cylinder intersections. FreeCAD's extended solid check passed on the checked STEP and again on the manufacturing STEP exported from the CADex project. Their volumes both measured 5,098.511291 mm³, compared with 5,098.513815 mm³ on the incoming file. The material section at Y = 8.5 mm measured 239.567729 mm² in all three files.

The offline supplier-based viewer showed all 14 annotations from its three sheets at desktop and phone sizes. Independent on-screen picks measured the 3.15 mm bore diameter, 4 mm flange thickness and 17.55 mm vertex spacing. Its display section enclosed 239.567392 mm² at Y = 8.5 mm. MuPDF compared all three A3 pages with their separately issued prints, including 847 vector paths. The input supplied nominal geometry. Material, finish and manufacturing tolerances remain unspecified.

## Section views and drawing references, CADex 1.3.0

An offline Chromium session opened the union holder and both issued conveyor widths using physical coordinates in section links. At Y = 8.5 mm the holder's display triangles enclosed 239.567560 mm². An independent native section of the editable solid measured 239.567729 mm². At Y = −9 mm each conveyor cut intersected the same 20 installed occurrences in both readers. The displayed areas totalled 5,689.197770 mm² and the native result was 5,689.337059 mm². Each occurrence's cap closed separately, including the bores in both pedestals. The viewer uses its display tessellation for the cut. Use `cadex section` for native area or a cut-boundary DXF. [Solid inspection](inspection.md)

Browser tests sample the rendered material and through-hole pixels of a drilled plate, reject a selection through its opaque cut surface and measure the original top face after reversing the retained side. They exercise WebGL2 and Canvas 2D, offline links on a 360-pixel viewport and an active cut at X = 33.125 mm across a live model revision. Run `node tests/viewer-section.mjs` for the analytical hollow-section and touching-occurrence fixtures and `node --experimental-websocket tests/browser.mjs` for the browser session.

The independently discovered drawing-family ambiguity in the 1.2 conveyor led to 15 explicit sheet references across eight source drawings. A separate PDF reader checked all 15 printed references at both widths against their destination shop marks. A common motor detail remains CV-500 and the roller stations resolve to CV-210-W100 and CV-211-W100 or their W150 revisions. Tests also exercise reciprocal references, independent part-local parameters, sheet ID fallbacks and invalid references.

## Conveyor change order, CADex 1.2.0

An independent agent received a copy of the 100 mm conveyor and the Windows executable. It used the shipped CLI to discover the design, preview and commit a single parameter edit with a source-revision guard, and issue the 150 mm package. The original SHA-256 remained `bcf9faa4c0bad6fb2a202343ae7541c83c258d84e6000354cf2d419b01c8e076`. The revised file and its packaged editable design both hashed to `5e4fb82fbebc2dd61642ef9a8c2f0bada522a17f34f6cb2cbe43a45a65c292b8`. [Conveyor project and drawing register](conveyor.md)

| Evidence | 100 mm belt | 150 mm belt |
| --- | --- | --- |
| Reopened installed STEP | 63 solids, 390 × 263.7 × 77 mm | 63 solids, 390 × 313.7 × 77 mm |
| Roller face, drive shaft, tail shaft | 120, 170, 152 mm | 170, 220, 202 mm |
| Developed tray | 240.168141 × 122 mm, four Ø4.5 holes | 240.168141 × 172 mm, four Ø4.5 holes |
| Cross tie, quantity two | CV-302-W100, 124 mm | CV-302-W150, 174 mm |
| Bearing purchase and location | Four 6001-2RSH, centres at Y = −9 and 129 mm | Four 6001-2RSH, centres at Y = −9 and 179 mm |
| Motor interface | One Pololu 4743, coupling radial clearance 0.025 mm | Same SKU, clearance and installed drive geometry |
| Service travel | Four screw-to-slot gaps certified above 0.30 mm over 0–8 mm | Same four continuous clearance requirements passed |

Each project passed 25 authored requirements. Its nine-pose mechanism sweep had zero collisions. The full belt geometry represents mid travel. The change affected six part solids, 19 installed placements and 11 printable sheets. Each package passed the integrity and manufacturing audit for 109 required files. The order BOM counts 62 items, including the complete gearmotor. Its rotating shaft and exterior account for two of the 63 physical solid occurrences.

FreeCAD 1.0 with Open CASCADE 7.8.1 independently reopened both issued sets and checked journal lands, housing counterbores, shaft-tip pin position, formed tray holes, belt volume and installed bearing locations. A separate DXF reader checked the closed cut contour, four bore circles, both bend lines, bend allowance and sheet width against the neutral-axis calculation. All 42 PDFs were rasterized and checked for page size, title blocks and overlapping text. Chromium opened both interactive assemblies offline, displayed the correct shaft dimensions and isolated the selected occurrence. The component drawings still require application-specific belt selection and inspection of manufactured fits.

Reducing the tray setback to 35 mm produced a measurable overlap with the motor mounting hardware. Reducing the take-up stroke to 6 mm invalidated the required 8 mm interval. Both invalid edit batches failed in preview and on guarded commit while preserving the original bytes. A deliberately tilted pedestal produced a measured 0.500000° angular error.

Run `cargo test --release --locked --test conveyor --test step_trim --test axes --test travel_clearance --test projection` for the targeted Rust regressions. The public `compare` command reports affected occurrences, stock and printed sheets when supplied the two editable revisions. [Revision comparison](inspection.md) · [Package verification](verification.md)

## Ordered factory drawing books

The 100 mm and 150 mm issued conveyor package sources each produced a 21-page drawing book. MuPDF 1.25.3 independently read all 42 pages and compared each to its issued single-sheet PDF. Media boxes, PDF drawing instructions, text, fonts, vector paths and 96 dpi grayscale renders matched on every page. The 100 mm book contained 21,510 vector paths and the 150 mm book contained 21,463. Both source packages also passed the manufacturing inventory check.

A three-page fixture compared A4 portrait, custom 386 x 234 mm stock and A3 landscape using the same checks. Regression tests cover requested print order, retained title-block sheet numbers, physical media dimensions, duplicate and missing IDs, invalid paper and a final-page font error while replacing an existing PDF.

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
