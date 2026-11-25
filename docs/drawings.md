# Engineering drawings

A drawing is a named, single-sheet definition in a project's `drawings` array. Set `ref` to the part or assembly ID. CADex rebuilds the model and projects it each time you export. PDF and SVG preserve the physical page size. Print at 100% to preserve the stated scale.

```sh
cadex export examples/fixture.json base_sheet base.pdf
cadex export examples/fixture.json installation_sheet installation.svg
```

Linear, radial and angular dimensions can carry named numeric inspection characteristics. CADex prints their IDs and deviations on the shop drawing and can issue a blank first-article form with matching limits. [First-article inspection records](first-article.md)

## Ordered drawing books

`cadex drawing-book PROJECT OUTPUT.pdf` writes one vector PDF page per drawing in the project's `drawings` array order. For a work order or a selected set of replacement pages, repeat `--sheet` with the case-sensitive drawing IDs in the required order.

```sh
cadex drawing-book examples/fixture.json fixture-book.pdf
cadex drawing-book examples/fixture.json setup.pdf --sheet installation_sheet --sheet base_sheet
```

Each page retains the individual drawing's paper dimensions, view scale, resolved mark and revision. Authored `sheet_number` and `sheet_count` values stay in the title block when selecting a subset. The success report lists each physical page's number, drawing ID, subject, printed mark, revision and size in mm. Select actual size when printing and choose stock for each page size in a mixed book.

An unknown or repeated selection, an empty project drawing set, or a failure laying out or encoding any selected page leaves the previous PDF intact. A source revision requires regenerating the book. Use `cadex validate PROJECT` to run the project?s engineering checks before issuing from a working design. An issued package can supply its own `design.json` as input; place the book beside that package to keep the issued file inventory intact.

## Sheet and coordinate system

| Field | Values and meaning |
|---|---|
| `id`, `ref` | Drawing ID and referenced model ID |
| `paper` | `A3` (default, 420 x 297 mm), `A4` (297 x 210 mm), or `[width_mm,height_mm]` for custom stock. Each side must be positive and no greater than 5080 mm, the PDF 1.4 page limit. The views, notes and title block must fit the chosen stock. |
| `orientation` | `portrait` puts the shorter side along the page width and `landscape` puts the longer side along the width. Omit to use the dimensions as supplied. |
| `scale` | Printed millimetres per model millimetre. Omit to fit a conventional scale automatically. An explicit scale must fit the sheet. |
| `title`, `number`, `revision`, `material`, `finish`, `tolerance` | Title block strings. The material can be inherited from the model's material assignment. |
| Configurable `number` | A drawing number can also be an array such as `["CV-205-W",{"expr":"belt_width"}]`. CADex evaluates it in the drawing subject's parameter scope. A 100 mm configuration carries the mark `CV-205-W100` on its title block, on assembly parts lists and in applicable cut lists. Ordinary text numbers retain their spelling. |
| `precision` | Decimal places for measured dimensions, from 0 through 6. Defaults to 2. |
| `notes` | Array of manufacturing instructions. A note can also be a list of text and numeric expressions, e.g. `["Bore to ",{"expr":"pilot_diameter"}," mm."]`. CADex formats each number at the sheet precision when it rebuilds the sheet. Long instructions wrap in the notes area. |
| Drawing references | Cite a sheet by ID with `["Match-ream with sleeve ",{"drawing_number":"sleeve_sheet"},"."]`. The printed reference follows the destination sheet's shop mark, including its own local parameter values. A sheet without an explicit number uses its ID. Notes, leader text and the title-block title, material, finish and tolerance accept these fragments. |
| `hidden_lines`, `overall_dimensions` | Both default to true. Overall dimensions use the body's bounding extents. Section views suppress hidden lines. |
| `isometric` | Set to `true` for an upper-right pictorial view, or use `{"corner":"front-left","height_mm":55,"scale":0.5}`. The four corners are front-right (default), front-left, rear-right and rear-left. Choose the paper height and optional independent projection scale. The inset fits the visible outline automatically when you omit the scale. It uses the assembled or exploded model, including when a principal view has a section. |
| `bore_table` | Set true to tabulate measured axis-aligned cylindrical bore segments. |
| `section` | Set `{"axis":"y","at":30}` for a section through model Y = 30 mm. X, Y and Z cuts replace the right, front and top view respectively. The adjacent view identifies the plane and direction. `section_y` also accepts a Y coordinate. |
| `sheet_number`, `sheet_count` | Positive integers for the title block, both defaulting to 1. Define a separate sheet ID for each page. The index must lie within the stated count. |
| `detail` | An enlarged rectangular crop of a top, front or right view. Set `source`, model-space `center` and `size` pairs, and a `scale` greater than the sheet scale. The default view labels the crop B. The enlargement occupies the upper-right area above notes and tables. |

The sheet uses third-angle projection. Model coordinates in the top, front and right views are respectively [X,Y], [X,Z] and [Y,Z]. The second model coordinate points up. Leader `offset_mm` and angular `radius_mm` are paper distances. A positive second component of a leader offset moves the label down the page. A number in a drawing can be driven by a parameter with `{"expr":"width-margin"}`.

If an anchor misses, the diagnostic gives the nearest projected point in model millimetres and its distance from the requested point. Linear dimension and callout diagnostics identify the array index and coordinate field. An out-of-view linear dimension reports the legal model-coordinate range for its `at` field at the current scale. Inspect the indicated feature before revising an anchor.

## Dimensions and leaders

A linear dimension can set `"auto_place": true` to keep its label readable after a parameter change. Its `at` remains the preferred line position in model coordinates. The renderer first tries that position, then searches outward in 1 mm increments on paper for space inside the same view. It keeps the label clear of projected edges and previously drawn text, arrows and lines. Equal-distance choices prefer the outside of the view. Both anchors and the measured value stay tied to the geometry. A crowded view with no clear position produces a drawing diagnostic. Omitting `auto_place` uses the authored line position exactly.

The following excerpts are fields within a drawing definition. The points must suit the drawing's model.

```json
{
  "dimensions": [
    {"view":"front","axis":"x","from":[0,0],"to":[{"expr":"width"},0],"at":-8,"tolerance":"±0.10"}
  ],
  "angular_dimensions": [
    {"view":"top","vertex":[0,0],"a":[40,0],"b":[0,20],"radius_mm":10,"tolerance":"±0.2°"}
  ],
  "radial_dimensions": [
    {"view":"top","kind":"diameter","center":[10,10],"anchor":[13.3,10],"offset_mm":[5,-8],"fit":"H7"}
  ],
  "callouts": [
    {"view":"top","bore_center":[10,10],"offset_mm":[8,-9],"tolerance":"+0.02/-0.00"},
    {"view":"front","anchor":[25,8],"offset_mm":[6,-8],"text":"GROUND FACE"}
  ]
}
```

- A linear dimension measures a horizontal or vertical distance in the selected view. `at` locates the dimension line along the other model axis.
- An angular dimension measures the smaller angle between the rays from `vertex` through `a` and `b`. All three points must meet projected geometry. Collinear or zero-length rays fail validation.
- Radial dimensions measure analytical cylindrical faces with axes perpendicular to the chosen view. The projected `center` and boundary `anchor` select a radius. `kind` accepts `radius` or `diameter`. Use `fit` and/or `tolerance` to append the designated fit and limits.
- A text callout's `anchor` snaps to a projected edge within 0.025 mm. Use `bore_center` in place of `anchor` and `text` for a leader that regenerates its diameter and axial length. When coaxial segments share a centre, set `segment` to their one-based index from the low-axis end. A segment spanning the entire model extent is labelled THRU. Shorter segments show their measured axial length. Bore callouts accept a `fit` or `tolerance` string.
- A threaded hole callout uses `bore_center`, a `thread` designation such as `M6 x 1 - 6H`, and `thread_depth` in mm or `"through"`. CADex checks that the stated depth fits the measured segment and checks through-bore geometry for the through option. Pitch, class, tap-drill selection and tool clearance are author inputs.
- The bore table lists measured diameter, axis, axial length and the low-end X/Y/Z distance from the model's minimum X/Y/Z planes. A counterbore contributes one row per straight segment. Extraction uses the analytical surface radius, end rings, area and inward normal. Interrupted holes, conical entries and oblique bores need explicit dimensions or annotations.

An enlarged detail reuses the source projection and clips its geometry to the requested model window. Target `view:"detail"` to dimension that enlargement using the source's coordinate system. A section and a detail can occupy one sheet when they use different source views. This excerpt magnifies a 12 × 12 mm region around a circular hole at X = 30, Y = 20.

```json
{
  "scale":1,
  "detail":{"source":"top","center":[30,20],"size":[12,12],"scale":4},
  "radial_dimensions":[{"view":"detail","kind":"diameter","center":[30,20],"anchor":[33.3,20],"offset_mm":[8,-9],"fit":"H7"}]
}
```

## Datums and geometric tolerances

```json
{
  "datum_flags": [
    {"label":"A","view":"front","anchor":[50,0],"offset_mm":[0,10]}
  ],
  "feature_controls": [
    {"view":"front","anchor":[50,8],"offset_mm":[15,-9],"characteristic":"parallelism","zone_mm":0.03,"datums":["A"]}
  ]
}
```

Datum labels use one to three uppercase letters and must be unique on the sheet. A feature control frame draws the characteristic symbol, the tolerance value and any datum references in separate cells. Use `diametrical:true` for a diameter symbol preceding the zone value. Supported characteristics are `straightness`, `flatness`, `roundness`, `parallelism`, `perpendicularity` and `position`. Form controls accept no datum references. Parallelism and perpendicularity require a datum. Every referenced datum must appear on the sheet. Datum precedence follows the supplied order. Design intent, datum selection and applicability of a particular standard require engineering review. Material condition modifiers and composite frames are outside the current symbol set.

## Assembly drawings

Use `parts_list:true` to list item number, quantity, part number and description. Fabricated part entries use their component drawings. Purchased entries use the ordering identity from the part or assembly definition. A leader on an internal supplier component shows the item number of the enclosing purchased unit. A balloon identifies a leaf occurrence by path and uses the generated item number. Place the anchor on the occurrence surface. Specify `point` in occurrence-local XYZ or `world_point` in assembled XYZ. The assembly renderer checks the anchor against the displayed occurrence and view. `exploded` maps an occurrence or subassembly path to a drawing-only XYZ offset. An ancestor and descendant offset add together.

```json
{
  "parts_list": true,
  "exploded": {"upper": [0,0,12]},
  "balloons": [
    {"path":"upper/nest","point":[12,0,6],"view":"front","offset_mm":[10,-12]}
  ]
}
```

The fixture installation sheet contains a complete example with matching occurrence paths. [Fixture project](../examples/fixture.json)

## Validation evidence and limits

Rust integration tests export PDF and SVG, check physical A3 dimensions, and compare nominal dimensions and manufacturing labels. One test writes and reopens STEP before extracting two coaxial blind bore segments. It checks the low ends at Z = 3 and 10 mm, diameters 4 and 7 mm, lengths 7 and 2 mm, and excludes a nearby external boss. A revision test changes a bore from 6.6 to 9 mm and stock thickness from 8 to 12 mm and checks the regenerated through-hole leader. Additional tests exercise all three section directions, balloon numbering, parts-list overflow and invalid geometry anchors. The fixture base PDF was rasterized for visual inspection, including its two counterbore shoulders, cut-material hatching and eight bore-table rows. [Drawing tests](../tests/drawings.rs)

View lines use tessellated projections. Printable precision controls decimal formatting. It does not increase the projection accuracy. Bore diameters and supported radial dimensions are measured from analytical cylinder surfaces. The PDF renderer supports Western European text and common diameter, degree and plus/minus symbols. SVG preserves Unicode text. The exporter checks document bounds and parts-list capacity and rejects overlapping item balloons. Review leader paths, text placement, tolerances, completeness of dimensions and process requirements before issuing a manufacturing package.

In assembly views, triangle adjacency is local to each solid. All solids participate in visibility, including bodies that partly cover an edge on another part. The conveyor roller proof checked the drive and tail units at 100 and 150 mm belt widths with hidden lines enabled. A transverse scan of each side view crossed the two visible sleeve outlines and the two hidden outlines of the fitted 18 mm shaft. Regression tests also cover a flush circular interface, repeated touching blocks and a partly occluded edge. [Projection tests](../tests/projection.rs)
