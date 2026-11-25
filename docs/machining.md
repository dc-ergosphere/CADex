# Planar machining setups and hole charts

A hole setup measures openings on one trimmed, planar material face. Use it to locate a drill pattern from a machine datum, check a purchased STEP part or document a block in its installed orientation. The chart follows the built solid when a part, pattern or assembly pose changes.

## Set the machine frame

A project can contain a `hole_setups` array. This example selects the top face of a mounting block. All lengths are in millimetres.

```json
{
  "id": "top_setup",
  "number": "DB-201",
  "title": "Drill block / top setup",
  "ref": "drill_block",
  "face_point": [35, 42, 16],
  "origin": [72, 4, 16],
  "outward": [0, 0, 1],
  "x_direction": [0, 1, 0]
}
```

- `ref` names the part or root assembly. For an assembly, supply `occurrence` as the root-relative path to one installed solid. The witness, zero and directions are expressed in the coordinate system of `ref`, including the installed placement. Coordinates can use parameter expressions from that subject.
- `face_point` must lie strictly inside the material portion of the selected face, clear of its boundary and holes. `outward` must match that face's oriented normal. A witness over an opening or on an edge fails selection.
- `origin` is the machine zero in the selected plane, and may lie outside the stock. `x_direction` is a signed, nonzero in-plane direction. The chart normalizes X, takes Z from the measured outward face normal and constructs Y as Z × X. Looking into the stock along −Z, positive X is right and positive Y is up. Positive depths increase into the part from the datum plane.
- `number` defaults to the setup ID. An ordinary drawing can reference it in a `notes` fragment such as `["Top drilling coordinates per setup ", {"hole_setup_number":"top_setup"}, "."]`. Renumbering a referenced setup updates the drawing. The drawing fails validation if the referenced setup is missing.

## Read a measured opening

CADex starts at each inner wire on the selected face. A complete circular rim normal to Z can lead to an inward cylindrical or conical wall. Shared native edges identify the following stage, shoulder, pointed tip, flat floor or exit. This supports circular segmentation, multiple coaxial stages and reverse-side inspection of an opening that expands farther into the stock. A hole across the back face behind an intact web is a separate feature.

Each `holes` row has the located centre, machine X/Y, measured inward axis when identified, actual entry diameter and termination. Cylinder and cone stages carry start/end diameters and cumulative depths. A cone also carries its full included angle. A drill with a conical point has distinct cylindrical full-diameter and conical tip depths. Through depth ends at the measured exit face. A blind depth ends at the measured floor or tip. A cross-drill, side breakout or unsupported termination is reported as interrupted or unknown, with a reason and an empty total depth. Earlier completed stages remain available.

`other_openings` records external bosses, annular recesses with a concentric island reaching the entry plane, approach-side obstructions and noncircular wires excluded from the hole list. The approach test intersects the exact trimmed faces of the selected solid along the opening centreline. A chart qualifies that axis on the selected solid only. Cutter diameter clearance, fixtures, other installed parts, tool reach, feeds, threads, drill-point specifications and finishing allowances require their own process planning. Keep taps and other manufacturing instructions in the part drawing.

## Produce and revise a chart

`cadex drawing-book block.json shop.pdf --include-setups` appends the declared setup charts in project order after the selected part and assembly prints. Each chart uses the same machine coordinates, vector geometry and continuation pages as its individual PDF. The command reports the page number, setup ID, shop mark, occurrence and page count for each chart. A project containing only setup definitions can issue a chart-only book with this option.

The bundled `drill-block` project has a local setup and a second setup on a block tilted 30 degrees in an assembly. They share the same physical zero and XY convention. In PowerShell, save the project from the JSON response and generate its shop files with the following commands.

```powershell
(cadex example drill-block | ConvertFrom-Json).result |
    ConvertTo-Json -Depth 64 | Set-Content -Encoding utf8 block.json
cadex hole-map block.json installed_setup --csv installed.csv --pdf installed.pdf
cadex export block.json inclined_station installed.step
cadex package block.json shop
cadex verify-package shop --manufacturing
```

The CSV is a machine-coordinate table with unscaled millimetres and up to nine fractional places. The first record gives the datum. Every later record repeats that frame, subject and occurrence. A hole can occupy several rows. `from_mm` and `to_mm` are cumulative stage depths, and `depth_mm` is the final verified termination depth. Empty measurements mean unresolved or inapplicable. Labels H1 onward sort by increasing Y and then X. A revision that changes the geometric order can change the label, so use coordinates and the setup revision when comparing charts.

The PDF shows the trimmed face outline, hole leaders, machine zero and axes, then lists the coordinates, diameters and depths alongside the sketch. Printed values round to 0.001 mm. Use the tabulated dimensions for machining. Each page contains at most 21 data rows. Continuation pages repeat the machine frame and label the holes on that page. If labels cannot be placed legibly, rendering reports the problem.

Use the normal `apply` edit protocol to add or replace a setup with `{"op":"put","kind":"hole_setup","item":{...}}` or delete it with `{"op":"remove","kind":"hole_setup","id":"top_setup"}`. Edits support preview and revision guards. Change the example's local `pattern_shift` parameter to move the four top holes while keeping both saved datums fixed.

The package contains the original project, model STEP files, ordinary shop drawings and `setups/<id>.csv` / `setups/<id>.pdf`. Manifest declarations associate each setup number and file pair with the model and occurrence. Manufacturing verification checks hashes, the source-defined right-handed datum, column semantics, stage continuity and basic PDF completeness. Package inspection does not recompute measured geometry. Rebuild from the packaged source or inspect its STEP independently when validating the physical design.

Add `position_inspection` to a setup to print a common diametrical limit beside the marked holes and inspect measured XY or registered instrument XYZ centers. See `cadex guide hole-position`.
