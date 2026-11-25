# Design tree and authoring catalog

`cadex tree PROJECT` rebuilds the project and returns a JSON report with format `cadex-tree/1` under the CLI envelope's `result` key. Give it a part or assembly ID to select one entry in `objects`. Object IDs are the keys of that map. The project-wide `roots` array lists the definitions with no consuming part or assembly. A cutting tool used as a linked solid is a dependency even if it has no physical occurrence.

```sh
cadex tree examples/fixture.json check_disc
cadex tree examples/fixture.json inspection_fixture
cadex catalog
```

The top-level `drawing_number_used_by` maps a sheet ID to the sheets that cite its printed mark. An object's impacted drawings include consumers of those marks, including details for independent parts that must be matched or assembled together.

Each object has these fields.

| Field | Meaning |
|---|---|
| `parameters` | Effective numeric scope after evaluating project and local definitions. The report also carries the project scope at the top level. |
| `parameter_definitions` | Authored expressions and numbers in that scope, before evaluation. |
| `datums` | Named frames in definition space. All definitions also expose the implicit identity frame `origin`. |
| `dependencies`, `used_by` | Direct object references upstream and downstream. References can come from a part's `source.ref`, a `linked_solid` feature, or an assembly instance. |
| `impact` | Transitive downstream object IDs, plus drawings and checks targeting this object or its downstream consumers. Use the IDs to select outputs for review after an edit. |

A part's `features` array follows rebuild order, numbered from 1. A feature may use the result of the previous feature, a pattern or mirror seed, or geometry linked from another part. These links appear under `previous_feature`, `source_feature`, and `source_part`. A STEP-based part lists its geometry asset SHA-256 and zero-based solid index. Original product labels appear under `step_product_name`. The imported root's `step_import` records the original file hash, hierarchy handling and any fallback reason. Material-bearing parts include their `material_id`.

An assembly lists every nested `occurrence`, including intermediate subassemblies. Paths use authored instance IDs separated by slashes. Each entry's row-major `world_transform` maps the referenced definition into the inspected assembly's coordinate system. `occurrence_count` includes the intermediate assemblies, `leaf_count` counts installed parts, and `bom` groups installed quantities by ordering definition. A purchased assembly contributes one item per occurrence. The geometric occurrence paths and leaf count include its internals. Workholding, cutters, and reference stock appear in a BOM only when explicitly installed as instances.

For the bundled fixture, changing `check_disc` can affect the `loaded_nest` subassembly, the `inspection_fixture` assembly, and the disc and installation sheets. A dependency report identifies what could change. Run an edit with `apply --preview` to rebuild a proposed revision and evaluate its checks and drawing layouts.

`cadex catalog` returns `cadex-authoring/1` with the runtime input allowlists and executable examples for all batch edits and part features. Each `inputs` list gives accepted top-level field names, including optional fields. Read the bundled authoring guides for dimensions, units and nested field formats.

- For an edit, start with `example_project` and send `[entry.example]` to `apply`. Each edit example uses a fresh copy of the project.
- For a feature, add a part to `example_project`. Give its `features` array the preceding operations at `feature_contexts[entry.context]`, then append `entry.example`. The examples use these supporting features for machining, finishing and pattern operations.
## Inspect material added or removed by a revision

Use `compare-material` to see where solid material changed. A relocated through-hole can leave the part's volume and outside dimensions unchanged. The comparison shows the material that filled the old hole and the material removed at its new position.

```sh
cadex compare-material block-before.json block-after.json drill_block drill-change
cadex compare-material machine-before.json machine-after.json inclined_station installed-change --occurrence working_block
```

Select a part to compare its two definition frames, or an assembly and the path of one installed leaf to compare both poses in that assembly's frame. The same path can reference a different part after a replacement. A part or leaf present in only one revision contributes its entire volume to that side of the comparison. Align both project coordinate systems to the engineering datum you intend to compare.

Open `comparison.html` offline. Blue marks added material and orange marks removed material. Toggle **Retained** to see their position inside the rest of the part. The occurrence list also permits inspecting one region alone. An unchanged part opens with its retained material visible.

`report.json` records both source revisions, coordinate frame, volumes, numeric volume balance and STEP file digests. Each disconnected solid within a region has a separate reopened and validated STEP file. The two inputs retain their original bytes. The output directory must be new so a failed Boolean operation or failed exchange check cannot replace an earlier result.

### Comparing close surfaces

`surface-deviation BEFORE AFTER OBJECT` samples the two model boundaries in both directions. It also accepts `--occurrence` for a selected installed leaf. Run it when a fine difference is important, including when a near-coincident Boolean cannot separate material into reliable volumes. The report gives the largest, mean and RMS observed distances for each direction, plus the source sample and nearest point on the other model. The target includes its trimmed faces and their edges.

Every distinct vertex is sampled. By default each nondegenerate edge is divided into 16 parameter intervals and each face into a 5 by 5 UV grid. Grid centres inside the trimmed face count as samples. Reports identify faces without interior grid samples. Increase `--face-grid` and `--edge-intervals` to examine convergence. The largest observation describes the sampled points. A global surface-deviation limit requires a separate bound between samples.

Read `distance_deflection_mm` alongside each observed distance. Each revision also reports the largest tolerance on its native topology. These describe the numerical model. A manufacturing acceptance limit comes from the drawing or the design authority. To cross-check the report, export both selected solids to STEP in the same coordinate system, then run `scripts/check-surface-deviation.py BEFORE.step AFTER.step REPORT.json CHECK.json` with FreeCAD's Python. It remeasures the two worst witnesses and independently samples the imported boundaries at different edge parameters and surface coordinates.

## Scalar design checks

Use `expected` with an optional nonnegative `tolerance` for a nominal dimension. The default tolerance is 0.000001 in the metric's units. For a limit, supply an inclusive `minimum`, `maximum`, or both. A check uses one comparison form. Numeric requirements may use `{"expr":"roller_face"}` syntax to follow the checked part's or assembly's evaluated parameters, including project parameters.

```json
[
  {"id":"roller_width","ref":"roller","metric":"z_mm","expected":{"expr":"roller_face"},"tolerance":0.01},
  {"id":"return_gap","ref":"conveyor","metric":"clearance_mm","first":"return_belt","second":"tray","minimum":1.5},
  {"id":"weight_budget","ref":"conveyor","metric":"mass_kg","maximum":25}
]
```

`cadex check-report PROJECT ID` evaluates the named requirement and returns the actual measurement, resolved requirements and a `passed` or `failed` status. For `clearance_mm` it also gives the occurrence paths, closest points on the solids and intersection volume at the authored pose. Validation, edit previews and manufacturing packages enforce these requirements. Their failure envelopes include the evaluated record under `check`. For clearance over a slider's full travel, see `cadex guide assemblies`.

## Worst-case dimensional tolerance stacks

Use a named `tolerance_stack_mm` check to bound a scalar assembly dimension formed by adding or subtracting manufactured lengths and offsets along one axis. The working model provides its nominal geometry. Supply manufacturing deviations from the design or supplier specification for each independent source.

```sh
cadex example axial-endplay
cadex check-report examples/axial_endplay.json axial_endplay
cadex validate examples/axial_endplay.json
```

The idler example has a yoke opening, a roller and two separately made thrust washers. All four lengths come from pairs of actual planar faces in the installed model.

| Source | Nominal mm | Manufacturing deviations mm | Sign |
|---|---:|---:|---:|
| Yoke opening | 30.30 | -0.040 to +0.060 | +1 |
| Roller width | 28.00 | -0.020 to +0.020 | -1 |
| Left washer thickness | 1.00 | -0.010 to +0.015 | -1 |
| Right washer thickness | 1.00 | -0.010 to +0.015 | -1 |

Nominal axial endplay is 0.30 mm. At minimum opening and maximum inserted widths the endplay is 30.26 - 28.02 - 1.015 - 1.015 = 0.21 mm. At the opposite corner it is 30.36 - 27.98 - 0.99 - 0.99 = 0.40 mm. Both fit the specified 0.20 to 0.42 mm limits. FreeCAD with OCCT 7.8.1 reopened the issued component STEP models for this example, measured the four supporting face spans and independently reproduced both extrema by enumerating the 16 endpoint combinations. Increasing the roller nominal to 28.05 mm yields 0.16 to 0.35 mm and misses the lower limit by 0.04 mm.

A shorter check can combine a measured face span with a supplier length.

```json
{
  "id": "remaining_length", "metric": "tolerance_stack_mm", "ref": "idler",
  "axis": [1,0,0], "minimum": 2.20, "maximum": 2.40,
  "sources": [
    {"id": "available", "occurrence": "frame",
     "face_points": [[4,5,10],[{"expr":"4+inside"},5,10]],
     "deviations_mm": [-0.04,0.06]},
    {"id": "catalog_roller", "nominal_mm": 28.00, "tolerance_mm": 0.02}
  ],
  "terms": [{"source":"available","coefficient":1},{"source":"catalog_roller","coefficient":-1}]
}
```

- Set `ref` to the checked assembly or part. `axis` is a nonzero direction in that object's coordinate frame. The report includes the normalized world axis and the mm units. Physical lengths are unsigned. Each term's nonzero signed integer coefficient supplies its direction. Its magnitude and that of the net coefficient for each source must be below 2^53. Specify `minimum`, `maximum` or both. Limits are inclusive.
- Each source has a unique CADex ID and one nominal definition. `face_points` selects two distinct parallel planar faces on one physical leaf `occurrence`. Give XYZ witnesses in the leaf part's local mm coordinates, in the interior of each trimmed face. For a single checked part, its occurrence path is its ID. `nominal_mm` supplies a nonnegative physical length. `offset_mm` supplies a signed offset or shared process bias that may cross zero. An authored length or offset identifies its origin as authored in the report.
- The native face pick defaults to 0.001 mm. Change `pick_tolerance_mm` on the check for a different modeling pick distance. A witness must select exactly one trimmed face. Both support normals must align with the stack axis to within 1e-10 in the sine of the angle, in either direction. Face spacing is the absolute projection of the difference of the two native surface witnesses on the first face's unit normal, measured in part coordinates. The report identifies both faces, occurrence, part, input witnesses and installed surface points and normals. Near-coincident supporting planes within 1e-7 mm are rejected.
- Give exactly one tolerance representation. `tolerance_mm: t` means -t to +t with t nonnegative. `deviations_mm: [lo,hi]` gives signed deviations added to the source nominal. The interval may lie entirely above or below nominal. Its endpoints must be ordered, and a physical length must remain nonnegative. Use an explicit zero tolerance for a fixed length. A source's numerical fields can use `{"expr":"..."}` in the source occurrence's local parameter scope. Sources without an occurrence use the checked object's scope, as do the axis, coefficients, pick distance and functional limits.
- Distinct source IDs can vary anywhere in their respective intervals. A pair of separately manufactured washers uses two independent occurrences. Repeated terms referring to one source describe the same physical variable on each use. CADex first sums those coefficients, then computes the lower and upper contributions once. The same source added and subtracted cancels. Distinct features with a shared setup error can retain their own nominal and individual tolerance terms and reuse one additional signed `offset_mm` source wherever that error enters. Declare shared behavior only when the process supports the relationship.
- Each source record reports its manufacturing range, coefficients, net coefficient and nominal and extremal contributions. A failed bound reports the worst result, margin shortfall, whether nominal already misses it, and the sources whose deviations shifted the chain adversely. Use this evidence to evaluate tolerance changes. Several tolerances can jointly consume the margin.

The calculation assumes rigid geometry at the specified pose, a one-dimensional linear chain, and simultaneous attainability of the independent source endpoints. Thermal growth, compliance, angular errors and statistical yield require their own model. Parameter arithmetic and native surface evaluation produce floating-point inputs. The stack converts their shortest round-trip decimal representations into rational numbers for projection, interval arithmetic and the decision at each bound. JSON reports round results to floating-point millimetres. This precision describes the calculation on the nominal CAD geometry.

## Inspecting installed cylindrical axes

`cadex axes` measures the axes of two actual cylindrical faces on journals, bores or other components. Identify each leaf occurrence by its path from the selected object. Pick an XYZ point on each face in that part's **local millimetre coordinates**. For a single-part comparison, use the part ID for both occurrence arguments and pick two distinct cylindrical faces.

```sh
cadex axes conveyor.json conveyor mechanism/drive/shaft mechanism/drive/block_L --first-point 6 0 -9 --second-point 14 4 29
```

The example compares a Ø12 journal with the Ø28 housing counterbore that locates its bearing. Picks must fall within 0.001 mm of exactly one trimmed cylindrical face. Set the distance explicitly with `--pick-tolerance MM` or a check's `pick_tolerance_mm`. Place the witness inside the axial and circumferential boundaries of the desired face. For example, a witness beyond a counterbore's shoulder can lie on the extended mathematical cylinder while missing the machined face. Ambiguous picks report candidate faces and diameters. Face indices in the results describe the current revision. The saved selection uses the local point.

The result reports each selected diameter, the snapped world-space surface point, a unit axis and a `station_world_mm`. A station is the projection of the selected surface point onto its own axis. The two scalar metrics describe different installation requirements.

| Metric | Definition |
| --- | --- |
| `axis_angle_deg` | Acute angle between the supporting lines, from 0° to 90°. Opposite axis vectors give 0°. Use a maximum angle for roller parallelism. |
| `axis_offset_mm` | Larger of the two perpendicular distances from each selected station to the other supporting line. Parallel lines give their centre spacing. For tilted or skew lines the value depends on the selected stations. |

For coaxial journals and housings, check both angle and offset. For parallel rollers with a specified centre distance, check the angle and use `expected` plus `tolerance` for the offset. On skew axes the report includes both individual station offsets and the corresponding world-space points on the opposite axis. These values describe nominal CAD geometry. The limits for machining or assembly come from the design.

```json
[
  {
    "id":"left_housing_offset","ref":"conveyor","metric":"axis_offset_mm",
    "first":"mechanism/drive/shaft","first_point":[6,0,-9],
    "second":"mechanism/drive/block_L","second_point":[14,4,29],"maximum":0.02
  },
  {
    "id":"roller_parallelism","ref":"conveyor","metric":"axis_angle_deg",
    "first":"mechanism/drive/shaft","first_point":[6,0,{"expr":"roller_face+9"}],
    "second":"mechanism/takeup/shaft","second_point":[6,0,{"expr":"roller_face+9"}],"maximum":0.05
  }
]
```

A witness coordinate expression reads the selected leaf part's parameters and the project parameters visible to that part. This lets an end journal's witness move with its shoulder after a width edit. The requirement limits and pick tolerance use the checked object's parameter scope. `check-report` includes the full axis measurement under `geometry`, including for a failed requirement.

## Comparing revisions

`cadex compare BEFORE AFTER` reads both files, rebuilds their models and reports the differences as `cadex-compare/1`. It writes no project, history, drawing or interchange file. Either input can be a saved revision file from the project's `.cadex-history` directory. `before_revision` and `after_revision` are SHA-256 hashes of the exact input bytes, including whitespace and a UTF-8 BOM.

```sh
cadex compare machine-100.json machine-150.json
cadex compare machine-100.json machine-150.json --object bearing_6001
```

An object selection includes that definition, its dependencies, their drawings and bills of materials. The `focus` field gives the selected definition's before/after measurements, part B-rep hashes and any purchasing identity. Occurrences include each installation of the selected definition and its physical descendants in root-assembly coordinates. A selected part can have identical geometry and move in one or more installations. Project parameters and material definitions are reported project-wide.

| Report field | Evidence |
| --- | --- |
| `project_parameters`, `definitions` | Definitions match by exact ID. For local parameter names, the source and evaluated value reveal changes caused by an upstream expression. Changed feature or instance fields are grouped by authored ID when available. Matching uses IDs independent of the project’s declaration order. |
| `occurrences` | Root ID and full occurrence path match installations across revisions. Added, removed, replaced and moved occurrences carry row-major rigid transforms to that root frame. Movement includes the translation delta in mm and the magnitude of the relative rotation in degrees. |
| `bom` | Per-definition ordering rows match by reference, with quantity and any supplier identity from the ordinary BOM command. |
| `drawings` | Drawings match by ID. SHA-256 covers the exported SVG bytes, including projected geometry, dimensions, title block and tables. A failed layout records its diagnostic and leaves other comparisons available. |
| `materials`, `checks` | Changed material and authored check records. Use `validate` or `check-report` to evaluate the requirements. |

For matched parts, CADex hashes the native B-rep serialization before rendering. Equal hashes mean the serialized content matched in this build. If encodings differ, the report compares part-local bounds, volume and surface area. When those gross measures agree, it intersects both solids and estimates material removed from the old part and added to the new part. This detects changes such as moving a drilled hole while preserving total volume. A small volume difference can accompany a different boundary or topology. The report records an inconclusive result when the intersection calculation fails or returns an inconsistent volume.

The length threshold is 0.000001 mm for each bound and for the magnitude of an occurrence’s translation. The rotation threshold is 0.0000001°. Area and volume use an absolute allowance of 0.000001 mm² or mm³ plus 0.000000001 times the larger measured magnitude. A matching set of measurements establishes agreement at those thresholds. The report includes the thresholds and distinguishes measured geometry from equality of the serialized B-reps.

Unchanged entries are omitted from the change maps. Source hashes can differ solely because of whitespace or declaration order. Both revisions use the same CADex build when comparing geometry and SVG content.

## Sections through installed solids

Place a plane by a world-space point in mm and a nonzero normal. A selected part uses its definition coordinates. An assembly uses its installed coordinates and reports every leaf occurrence and zero-based solid index, including solids the plane misses.

```sh
cadex section examples/conveyor.json conveyor --point 0 -9 0 --normal 0 1 0 --x-axis 1 0 0 --dxf pedestal-section.dxf
```

The result gives a right-handed orthonormal frame. Its origin is the nearest point on the plane to world zero. By default its U axis follows world +X projected onto the plane, or +Y when the absolute X component of the unit normal reaches 0.95. Supply `--x-axis` to choose a different direction. Its projection must be nonzero. V is normal crossed with U. Convert a reported UV point to world coordinates with `origin_mm + u * x_axis + v * y_axis`. Moving the input point along the same plane preserves this coordinate system.

The Open CASCADE intersection uses each solid's interior. A cut reports `area_mm2`, a list of planar regions with centroids in UV, and closed outer and hole loops with their bounded areas and perimeters. Each region's material area subtracts its holes. `coplanar_boundary` identifies a solid face lying on the plane and gives its area separately. `cut_and_coplanar` covers steps where part of a section is exposed surface. `touching` marks a line or point contact and `empty` a miss. Numerical contact classification uses the native kernel's geometric tolerances. A plane exactly on the interface between two touching solids counts neither mating end face as cut material. Offset the plane into either solid to inspect its section.

`sum_occurrence_area_mm2` adds the individual material cuts. `union.area_mm2` combines those planar regions, counting each occupied point once. `overlap_area_mm2` is their difference, so a triple-covered patch contributes twice its area. The optional DXF contains only the union boundary in the reported UV frame on layer `CUT`, at 1:1 in mm. A miss produces an empty drawing. Lines, trimmed circular arcs (polyline bulges) and full circles retain their native geometry. Ellipses, splines and other curves use chords for the DXF and JSON polyline, with target deflection `--chord-tolerance` in mm (default 0.01, minimum 0.0000001). `linearized_edges` counts the affected native edges. Use `area_mm2` for native area and `dxf_area_mm2` for the area enclosed by the exported curves.

In the shipped 100 mm conveyor, the example plane cuts both left bearing pedestals 4 mm into their counterbores. Each material section is 1,056.247840 mm², from a 52 × 6 mm foot and a 34 × 40 mm upright less a Ø28 mm seat. The two vertical clamp bores miss this plane. The assembly's section combines 20 contributing solids into seven material regions with nine boundary loops.
