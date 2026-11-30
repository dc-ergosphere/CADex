# STEP exchange

## Exchange a moving assembly

`export-motion` resolves fixed part groups, installed slider and revolute datums, absolute positions and reachable ranges from the CADex project. It recognises a slider and rotary follower that share a bounded parameter and derives their signed travel per revolution. Each target writes a new directory and checks the STEP solids against the source assembly at its exported pose.

```sh
cadex export-motion examples/xy-stage-threaded.json xy_stage A-standard --target ap242
cadex export-motion examples/xy-stage-threaded.json xy_stage B-inventor --target inventor
```

**AP242.** Open `A-standard/mechanism.step` directly. This is a single ISO 10303-21 file using the AP242 Edition 2 MIM schema. It carries the assembly B-reps, installed product occurrences, a kinematic topology, link frames, fixed connections, bounded motion and the initial mechanism state. Coaxial screw rotation and translation are coupled with a screw pair. The receiving application determines which of these entities it exposes to its solver and assembly browser. This profile exercises the Part 21 representation. AP242 Domain Model XML is a separate exchange route. [Published EXPRESS schemas](https://www.mbx-if.org/home/mbx/resources/express-schemas/) · [ISO kinematic pair definitions](https://ap238.org/SMRL_v8_final/data/resource_docs/kinematics/sys/6_schema.htm)

**Inventor.** Extract the complete B directory. Open `geometry.step` using Convert Model as an assembly and save the converted assembly and its component files. With that top-level assembly active, run `Build mechanism.iLogicVb` as an external iLogic rule. Keep the STEP available for its SHA-256 check. The rule uses the converted part files to construct a separate `NativeMotion.iam`. It builds rigid component groups, travel constraints and coupled spindle joints, and measures a partial-turn displacement before saving the result. Keep the imported parts and the generated subassemblies together when moving the native assembly. The native build log records the tested direction and travel preset. This route targets a screw-driven axis with bounded linear travel. [Inventor rotation–translation constraints](https://help.autodesk.com/cloudhelp/2024/ENU/Inventor-API/files/AssemblyConstraints_AddRotateTranslateConstraint.htm)

Ordinary `export PROJECT ASSEMBLY file.step` and manufacturing packages continue to issue the positioned geometry exchange. Use the motion command on the authored CADex mechanism. A source STEP containing only solids and placements supplies insufficient information to reconstruct a drive.

CADex checks the exported geometry and kinematic data. Executing the generated rule and exercising native motion in Inventor still require a recipient-side test.

## Diagnose and repair trim errors

`diagnose-step` reads the incoming STEP and reports strict native B-rep validity, indexed topology failures and measured edge-to-face-trim discrepancies for each translated solid. Read `result.valid` to distinguish a completed diagnosis from a valid shape. Each index refers to the original solid's one-based OCCT topology traversal. STEP entity labels use a separate numbering scheme.

```sh
cadex diagnose-step incoming.step
cadex repair-step incoming.step checked-copy --max-deviation-mm 0.001
cadex inspect-step checked-copy/repaired.step
cadex import-step vendor.json holder incoming.step --repair-within-mm 0.001
```

Choose the maximum drift from the part's tolerances. Both correction commands require an explicit value in millimetres. The ordinary `import-step` continues to require valid solids. The opt-in import evaluates the original input, embeds both complete STEP byte streams by SHA-256 and attaches the evidence to the imported root's `step_import.repair`. Project validation verifies both embedded hashes. Downstream features can use the checked solid as their base.

A successful `repair-step` publishes three files together in a new directory. An existing path or a failed verification stops publication. `source.step` retains every original byte, including product data and styling. `repaired.step` contains the checked solid. `repair.json` records the original path, both hashes, changed edges and faces, local tolerances, measurements and drift checks. An incoming file that passes strict B-rep validity and OCCT's Boolean continuity check passes through byte for byte, including any assembly hierarchy. A rewritten STEP is a new geometry exchange file. Use `source.step` for the supplier's original metadata.

### Supported corrections

The correction handles one hosted manifold solid bounded by planes and cylinders. It can reparameterize a spline trim on a cylinder while keeping the 3D curve. A misplaced polynomial cubic or lower-degree 3D spline can also be corrected at the intersection of two cylinders. The fitter retains the small cylinder's azimuth, computes both intersections along its generator and requires a single branch inside the budget. It differentiates the cylindrical intersection and fits cubic Hermite curves with double interior knots. This preserves C1 continuity in both the spatial edge and its face parameterizations. It retains existing vertices, face supports and topology. It rejects ambiguous branches, unsupported surface types, unmatched topology order and incomplete verification.

The repaired in-memory solid and its STEP readback must both pass strict topology, closed-shell, positive-volume, self-intersection and Boolean continuity checks. The latter catches structurally C0 spline edges that can pass a conventional B-rep validity test. Diagnosis reports both results. Readback compares every ordered face support, topology count and local vertex, edge and face tolerance. The tolerance comparison allows numerical roundoff of the larger of 0.0000000000001 mm and one billionth of the original value. It guards the volume change, coordinate extents and both directed sets of trimmed-face samples. Three measurements in `repair.json` answer different engineering questions.

| Field | Meaning |
| --- | --- |
| `continuous_3d_edge_control_bound_mm` | A numerical upper bound on paired 3D edge positions. Cubic spline differences lie in the convex hull of their control-point differences on each knot span. STEP translation adds a separate bound from line endpoints, circular sweeps or positive-weight rational Bezier spans. Floating-point padding is included. |
| `sampled_surface_deviation` | Maximum measured distance to the corresponding *trimmed face* in each direction. Samples include the spatial edge, the independent face-boundary curve and classified interior points. Sampling leaves the continuous face-interior Hausdorff distance unproven. |
| `changes[].final_curve_to_trim_mm` | OCCT's numerical maximum discrepancy between a corrected 3D edge and its face parameterization. Each repaired relation must fit its existing edge tolerance. |

The public regression uses a 24 mm diameter, 14 mm long cylinder with a 6 mm transverse bore at mid-height. Its independently generated STEP contains a deliberately misplaced cubic control point on the cylinder intersection. Run `cargo test --release --locked --test step_repair` to reproduce diagnosis, bounded correction, provenance, overwrite protection and rejection of a tighter cap. [Fixture](../tests/fixtures/cross_drilled_trim.step)

## Import a vendor part or assembly

Import a vendor assembly into an existing project under a CADex ID. The example uses a fixture supplied with the source distribution.

```sh
cadex init vendor.json
cadex import-step vendor.json jig tests/fixtures/freecad-nested.step
cadex bom vendor.json jig
cadex measure vendor.json jig
cadex export vendor.json jig jig.step
```

`result.imported` reports the root ID, created part and assembly IDs, solid occurrence count, source SHA-256 and hierarchy status. Check the status before relying on the BOM to count repeated products.

| `hierarchy` | Result |
| --- | --- |
| `preserved` | Each STEP product definition becomes one CADex part or assembly. Instances reference their shared definitions and retain their parent-relative rotation and translation. |
| `single_part` | A single product with one solid becomes a part under the requested ID. |
| `flattened` | Each solid from the kernel's whole-file import becomes a part in its placed coordinates. Multiple solids are grouped under the requested root. The `fallback_reason` field explains which relationship or check prevented named import. |

The root's `step_import` field records the status, fallback reason and original master hash. `step_assets` embeds the original bytes and, for preserved assemblies, a local STEP asset for each unique leaf product. The project can rebuild after the external file moves. You can append machining features to an imported part, change an assembly placement, or use the part as a drawing reference. Upstream feature history, constraints, colors, materials and product manufacturing information require separate authoring in CADex.

Imported definitions have a portable CADex ID and their original `step_product_name`. The exporter writes the source product label back to STEP. The root takes the ID specified on the command line. Other IDs are derived from product labels, avoiding reserved names and existing IDs. Instance paths use usage names, with the reference designator and usage ID as fallbacks. Repeated sibling labels gain a numeric suffix. Embedded slashes become a Unicode division slash so each instance occupies one path segment.

## Supported assembly geometry

The Rust reader follows single-root product-definition trees in a Part 21 DATA section. It associates each immediate child usage (`NEXT_ASSEMBLY_USAGE_OCCURRENCE`) with its `CONTEXT_DEPENDENT_SHAPE_REPRESENTATION`. A `REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION` and its `ITEM_DEFINED_TRANSFORMATION` relate a pair of local 3D axis placements. Origins use the length unit of their respective representations. CADex composes parent and child transforms in millimetres. The ISO implementation guide describes this representation and the alternative mapped-item representation. [ISO/TS 10303-1345, Annex F](https://www.steptools.com/stds/smrl/data/modules/item_definition_structure/sys/f_guide.htm)

Open CASCADE reads every leaf B-rep in definition coordinates and independently translates the complete input. A local leaf asset omits auxiliary occurrence axes from the representation's direct geometry list so the standalone reader applies each placement only once. Before accepting the tree, CADex matches the located leaves against the whole-file translation by count, volume, surface area, center of mass and axis-aligned bounds. A mismatch triggers the reported flat import. Untranslated or empty files fail the import.

The supported subset includes rigid placements, SI length units and conversion-based lengths such as inches. Product labels support direct text, apostrophes, literal backslashes and Part 21 Unicode escapes. Multiple top-level trees, complex products with several leaf solids, mapped-item-only assemblies, unsupported text encodings, and non-rigid relationships can trigger flat import when the kernel can read their solids. Externally referenced documents must be consolidated into a self-contained solid STEP master before import.

Very small rotations can have a measurable effect on a part far from the placement origin. The importer preserves the signed axis and angular magnitude using the quaternion vector when a direction cosine rounds to one. An exchange test reimports a part one million millimetres from the origin at both positive and negative 0.000000008 radian rotations and checks its named occurrence and centre.

Concurrent Rust callers can read an in-memory STEP document through `cadex::step::read_solids`. CADex serializes each native STEP translation because the OCCT controller shares process-wide state. Parsing the product tree, rebuilding the model and validating the translated solids can proceed independently across documents.

## Qualification

`cadex export` reopens the STEP it writes and validates every recovered solid. For assemblies it matches each placed leaf to one recovered solid by volume, surface area, center of mass and bounds. This catches a missing, duplicated or shifted internal component even when the outer envelope and total volume still agree. An invalid recovered solid is reported with its bounds and any source occurrences at that location.

At an oblique tube cut or a hole through a curved face, an edge has a 3D curve and a 2D trim on each adjoining surface. A STEP reader can reconstruct tighter tolerances or approximate the trim differently. When a definition fails readback, CADex works on a private export copy. It can project the existing ellipse or spline onto its cylindrical, conical or toroidal support. It can also rebuild the correspondence between edge and face parameters, checking each original topology tolerance. For notches between two cylinders, it can fit their mathematical intersection if the entire replacement curve stays within the original edge tolerance. Bézier control points bound the deviation over each span. Each accepted STEP copy must reopen with valid topology, pass the self-intersection check and match the source mass properties and extents.

The fast bounding box encloses the solid and can depend on how a trim is represented. When centroid, volume and area agree but those boxes differ, CADex compares non-triangulated surface extrema with the same dimensional tolerance. The conveyor regression covers sleeves of diameter 40 mm, bore 18 mm and a 3 mm transverse pin hole at two roller widths. It verifies individual parts and installed pairs and rejects a 0.001 mm placement error. [Regression tests](../tests/step_trim.rs)

FreeCAD 1.0 with OCCT 7.8.1 reopened the 100 mm and 150 mm conveyors and checked each of their 63 solids for B-rep validity and self-interference. Each sleeve retained six analytical faces and sixteen edges. Gauss–Kronrod volume integration after readback gave 120104.41355308 mm³ and 170212.81637784 mm³. Both agree within 0.00000001 mm³ with an independent calculation that integrates the length of material removed across the drill's circular section. These figures use higher-order integration than the standard CLI volume report.

FreeCAD 1.0 with Open CASCADE 7.8 exported the same nested jig using AP203 `CONFIG_CONTROL_DESIGN` and AP214 `AUTOMOTIVE_DESIGN`. A 7 × 3 × 2 mm bar occurs twice in a cradle, and that cradle occurs twice in the jig. The two root occurrences rotate around different axes. Both inputs produce one part definition, two assembly definitions and four leaf occurrences.

| Occurrence | FreeCAD center of mass in mm |
| --- | --- |
| Front/Left | (14.5, 3, 11.5) |
| Front/Right | (27.5, 4, 14.5) |
| Rear/Left | (−10, 10.5, 6.5) |
| Rear/Right | (−11, 13.5, −6.5) |

Integration tests check those centers within 0.0000001 mm and repeat the AP214 check after exchanging the project through the public export and import commands. Other cases check reversed representation relationships, offset and rotated source axes, conversion-based inch placement, Unicode usage labels and preservation of placed geometry in fallback imports. The expected centers for the offset source axes were also measured independently in FreeCAD. Run `cargo test --locked --test step_import` to reproduce the checks. [Integration tests](../tests/step_import.rs)

A separate CLI exchange of the two-stage spur-gear demonstrator recovered seven solid occurrences and five distinct part definitions. The imported BOM counted three journals and one each of the bed, compound gear, input gear and output gear. [Transmission model](../examples/gear_train.json)
