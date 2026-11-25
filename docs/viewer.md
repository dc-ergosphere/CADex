# Inspect a 3D model

Run `cadex view PROJECT [OBJECT]` to open the local 3D viewer in the default browser. Omitting the object selects the largest top-level assembly or a standalone part. The command prints the URL, object ID and source revision. Keep it running while reviewing the model. Ctrl+C closes the server. Use `--no-open` to receive the URL in JSON and `--port` to choose a specific port.

```powershell
.\cadex.exe view examples/fixture.json inspection_fixture
```

The viewer follows the interaction model of ATK Mesh. Drag to orbit, right-drag or Shift-drag to pan, and scroll to zoom. Use the view controls for an isometric or orthographic orientation and Fit to frame the visible geometry. Switch between shaded faces, shaded faces with edges, and wireframe. The edge display follows the CAD model's boundary curves. Use the occurrence list to hide individual components or isolate one instance of a repeated part.

Click a surface to pick its occurrence and coordinates in model millimetres. For a live project, the JSON endpoint at `/selection` carries the current pick. The `surface` command resolves the pick against the trimmed solid. The viewer refreshes after a project edit. A saved HTML view embeds the geometry and browser code and opens from disk without a running CADex process.

## Dimensions in the 3D view

Overall X, Y and Z dimensions appear when the viewer opens. They give the visible model's extents along the world axes in millimetres. Isolate an occurrence to see its placed extents. An axis pointing straight at the camera has no visible dimension line in that view. Orbit to see it, or read the three extents in the footer.

In **Dimensions**, choose a drawing sheet to overlay its authored dimensions, tolerances and measured bore callouts. For repeated components, choose the occurrence you want to inspect. The annotations follow the model as you orbit. Linear and angular annotations retain the drawing's projection or section plane. Dimensions from an exploded layout belong to the exploded sheet.

Use the measurement controls to inspect geometry directly, including on imported STEP solids. Click a cylindrical face for its diameter, or select two parallel planar faces for their perpendicular spacing. These values come from the CAD surfaces. For a point-to-point distance, click two locations. Vertex snapping uses CAD vertices. A free surface click uses the displayed triangles and yields an approximate distance. Interactive measurements belong to the current viewer session and clear when the model reloads. For a permanent dimension, add it to a drawing in the project and export the view again.

```powershell
.\cadex.exe export examples/fixture.json inspection_fixture fixture.html
.\cadex.exe capture examples/fixture.json inspection_fixture fixture.png --view iso --mode edges
.\cadex.exe capture examples/fixture.json inspection_fixture nest.png --occurrence upper --view top
```

`capture` renders a PNG directly in Rust using the placed solids, surface normals and CAD edges. Its orthographic views are `iso`, `top`, `bottom`, `front`, `back`, `left` and `right`. The available modes are `shaded`, `edges` and `wireframe`. Set `--width` and `--height` in pixels. For an assembly, `--occurrence` accepts a leaf path or a subassembly path from `tree`. The result records the view, visible occurrences, pixel size and triangle count. Dimension overlays are interactive HTML features. Use the drawing sheets for dimensioned prints.

Every manufacturing package includes a self-contained HTML view for each top-level design. Open the corresponding file listed in the manifest's `views` map.

On assemblies with supported parameter-driven sliders or rotary joints, open **Motion** to change the installed pose. A spindle coupled to a linear driver also accepts signed turns relative to its authored position. For the XY stage, enter −0.25 turns on the X spindle and press Enter to advance its carriage 0.25 mm. **Restore authored pose** returns to the position used by the drawings. Motion uses the declared joint relationships and limits. Contact forces, friction and reversal loss require separate analysis. Drawing annotations and native measurements are available at the authored pose.

To share an inspection close-up, choose the visible occurrences, set the section, pan and zoom, then use **Copy section link**. Links store the visible occurrence paths and camera target in model millimetres. An agent can specify repeated `show=PATH` fields and `detail=X,Y,Z,HALF_HEIGHT,YAW_DEG,PITCH_DEG` in the URL fragment. For the detailed XY stage, this link fragment shows the X spindle and carriage on a longitudinal section through the working nut:

```text
#show=spindle&show=slide%2Fblock&section=y,0,higher&detail=30,0,21,4.5,0,0&overall=0
```

Open **Section** to cut the visible model perpendicular to X, Y or Z. Enter an assembly coordinate in millimetres or drag the slider. **Keep higher coordinates** reverses the retained side. The tinted material follows each visible occurrence and leaves its bores open. A newly exposed CAD face can be picked and measured. The tinted cut surface is generated from the display triangles. Drawing dimensions continue to describe the complete design.

**Copy section link** saves the plane and retained side in a URL. Agents can also append `#section=y,-9,higher` to a live viewer URL or exported HTML file URL to open a specific cut. Coordinates clamp to the assembly bounds. A live rebuild preserves the current cut position.

Give `view` or `capture` the same physical plane with `--section Y=-9 --keep-higher`. The default retains lower coordinates. The live command returns `viewer_url` with the cut and the base `url` for automation. The PNG command cuts each installed solid in the native kernel and reports its newly exposed area in `section.cut_area_by_occurrence_mm2`. Coplanar mating faces retain their surface appearance. A plane outside the assembly extent or a selection containing no retained material produces a diagnostic.

```sh
cadex view examples/conveyor.json conveyor --section Y=-9 --keep-higher --no-open
cadex capture examples/conveyor.json conveyor pedestal.png --occurrence mechanism/drive/block_L --section Y=-9 --keep-higher
```

The browser implementation adapts the camera interaction, axis control and lighting from the MIT-licensed ATK Mesh viewer at revision `67ae6b9`. CADex supplies its own placed B-rep surfaces, CAD edges, occurrence identities and selection verification. The browser code and binary distribution carry the upstream notice. [ATK Mesh source at the reference revision](https://github.com/NathanChambers/mesh-workbench/tree/67ae6b9199ba7f94b103de89477c8db6decd73f5/web)

When a section passes exactly through a stepped shelf, the native PNG keeps the exposed shelf in its original colour. The adjacent material cut through the same solid receives the section colour. Each occurrence's analytic area and the drawing's hatch loops come from the same interior regions used by `cadex section`. Curved contours are sampled for display only.

## Exploded drawing views

Open **Explode** in the live viewer or an exported HTML assembly. Choose a shop drawing and, for nested subjects, its installed occurrence. The separation slider runs from 0 to 100% of the drawing’s authored displacements. The panel also shows the resolved drawing instructions. Select **Assembled** for the normal model without item balloons.

CADex reads the existing drawing fields `exploded`, `parts_list` and `balloons`. A leaf inherits all the translations assigned to its path and ancestors. A nested drawing’s offsets rotate with its installed subject. If a sheet has only balloons it supplies an installed identification view. The manufacturing model, mates and checks retain their installed placements.

Click a numbered balloon, the matching item in the panel, or a visible face. The native face, occurrence row and item markers then identify the same physical leaf. Balloon numbers follow the printed parts list, including purchases ordered as a group. Multiple leaves can have the same order item. A balloon stays attached to its authored face as you orbit, including when another part covers that face. Hiding the occurrence or clipping away its anchor disables the balloon. Use **Isolate drawing occurrence** to inspect a complete nested subject, or isolate an individual leaf under **Occurrences**.

A section clips geometry at its *displayed* world coordinate. Visible overall extents include the separation. Per-part drawing dimensions follow the translated part and retain their nominal values. A multi-owner authored dimension appears when its owners have the same display translation. Free-point distances and parallel-plane measurements across differently displaced parts show both installed and displayed spacing. Native surface queries, copied selection `point_mm`, and the live `/selection` endpoint retain the installed coordinates. The selection card also shows the display point for a displaced leaf.

**Copy view link** records the drawing, occurrence, percentage and active cut in the URL fragment. For example, `#explode=y_build&scope=slide%2Fupper&separation=50` opens the stage’s upper axis half separated. A live rebuild resolves the saved sheet and scope against the new revision and returns to assembled placement if the view has been removed.

The native capture command uses the same drawing placements and balloon anchors. It reports installed and displayed balloon witnesses, native face ordinals and output pixel coordinates alongside the PNG. Use `--scope` when the same drawing occurs more than once. `--occurrence` independently limits visible geometry. At a new camera angle the viewer and capture lay out the labels in screen space; use the original sheet PDF for its controlled orthographic presentation.

```powershell
cadex capture examples/xy-stage.json xy_stage y-build.png --explode y_build --scope slide/upper --separation 50 --view iso --mode edges
Copy-Item examples/fixture.json fixture-service.json
cadex apply fixture-service.json examples/fixture-service-views.json
cadex export fixture-service.json inspection_fixture service.html
cadex export fixture-service.json lift_disc lift-disc.pdf
cadex capture fixture-service.json inspection_fixture disc-half.png --explode lift_disc --scope upper --separation 50 --view front
cadex capture fixture-service.json inspection_fixture disc-half-cut.png --explode lift_disc --scope upper --separation 50 --occurrence upper/disc --section z=29 --view top
```

The IF-S01 example lifts the disc 22 mm. At 50% its marked anchor moves from (50, 18.1, 18) to (50, 18.1, 29) mm. The IF-S02 preset lifts the nest and withdraws the two matched guide pins. The full exploded installation sheet combines ancestor and leaf offsets to raise the disc 34 mm. [Service drawing batch](../examples/fixture-service-views.json) · [Fixture design](../examples/fixture.json)


## Share a drawing measurement view

In **Dimensions**, select a drawing and, for a repeated part, its installed occurrence. **Copy dimension view link** includes that selection, the overall-dimension toggle and any active section or exploded arrangement. For the supplier holder, append `#drawing=UH-02&overall=0` to open its transverse-section dimensions. An assembly link can include `drawingOccurrence=station%2Fpin`. A missing sheet or occurrence opens the dimensions panel with a diagnostic. Share the exported HTML file alongside a local file link so the recipient can open the same model.
