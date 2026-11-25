# Straight rack and pinion carriage

The positioning carriage holds a movable work stop on a captured T guide. Turning the 20-tooth thumb pinion translates the finished work stop through 24 mm of travel. A stationary shoulder post supports and retains the pinion. A press-in dowel runs in a round-ended slot to limit mechanical overtravel. The seven-sheet order includes the bed, integral rack and slide, pinion, shoulder post, stop pin, fence and assembly. Two purchased countersunk screws attach the fence. [Editable carriage](../examples/rack-carriage.json) · [Pinion geometry](gears.md)

## Generate a rack

```json
{"id":"teeth","op":"spur_rack","teeth":18,"module":1.25,"pressure_angle_deg":20,
 "backlash":0.16,"width":6,"base_height":8.5,"root_radius":0.30,"origin":[0,0,0]}
```

The origin is the left end of the pitch line at the lower Z face. The rack starts and ends at the centre of a tooth space. Teeth repeat along +X, point toward +Y and extrude along +Z. The first tooth centre is half a pitch from the left end. Rotate the finished part or its occurrence to place it in a different machine frame. The primitive supports the same additive, cutting and intersection modes as other part solids.

| Input | Meaning |
|---|---|
| `teeth` | Integer number of complete teeth, 1–256 |
| `module`, `width`, `base_height` | Positive module, Z face width and solid backing thickness **below the roots**, in mm |
| `pressure_angle_deg` | Angle between the flank and the Y direction, 14.5°–30°, default 20° |
| `backlash` | Nominal linear backlash of a pair with the same setting on both members. Defaults to zero |
| `root_radius` | Exact tangent circular root round, in mm. Zero requests a sharp root |
| `origin` | XYZ pitch-line reference point, in mm |

For module *m* the linear pitch is π*m*, addendum is *m* and dedendum is 1.25*m*. The complete rack length is the pitch times the tooth count. For a backlash setting *b* the tooth thickness at the pitch line is (π*m* − *b*)/2. Thickness at height *h* relative to that line decreases by 2*h* tan(α). The root and tip lands must remain positive. A root fillet may rise at most 0.25*m* from the root line, so the round stays below the nominal addendum of the mating pinion. Both sides of every tooth use exact straight segments and circular root arcs. These are zero-profile-shift, external spur profiles. [KHK Gear Technical Reference, rack and spur gear](https://khkgears.net/new/gear_knowledge/gear_technical_reference/calculation_gear_dimensions.html)

`gear_data: true` on the part drawing prints the generating dimensions, rack length, pitch, first-tooth station, reference thickness and fillet radius. An additive backing can become internal to subsequent stock. The illustrated slide identifies its own physical machining datum, 40 mm from the rear deck face to the pitch line, and includes an enlarged tooth detail.

## Inspect an installed mesh

```json
{"id":"working_mesh","ref":"rack_carriage","metric":"rack_mesh",
 "rack":{"occurrence":"slide/rack","feature":"rack"},
 "pinion":{"occurrence":"wheel","feature":"teeth"},
 "minimum_face_overlap":5.9,"minimum_end_margin":{"expr":"2*pitch"}}
```

The check resolves the named additive features on separate installed leaves. It compares module and pressure angle, the pinion-axis direction and distance from the rack pitch line, overlap of the toothed face widths, the projected pitch station on the finite rack, and tooth indexing. Reversed pinion axes and nested rigid placements are supported. `minimum_end_margin` is the required distance from the projected station to either rack end and defaults to one pitch. `minimum_face_overlap` defaults to zero and a positive physical overlap is required. Limits accept millimetres and expressions in the checked assembly scope.

When the two backlash settings differ, the nominal combined backlash is their average. At the centred index each side has half of that pitch-line allowance. Moving the index within the available allowance consumes clearance on one flank. CADex computes the signed pitch-line indexing error and compares the native minimum installed solid distance with the remaining nominal normal gap. It projects two flank witnesses per member onto the finished trimmed geometry near the mesh, checks their normal directions and reports the residuals. The report also contains closest points and solid intersection volume. Subsequent machining that removes the checked flanks causes a failure.

Module must agree within 0.000000001 mm, pressure angles within 0.0000000001 radians, axis directions within 0.00001° and centre distance within 0.00001 mm. The two indexed rack witness residuals must be at most 0.000001 mm. The pinion uses the existing interpolated involute, so its witness and whole-pair clearance allowance is 0.000001 mm plus 0.0002 times the pinion module. A positive solid intersection above 0.00000001 mm³ fails the pose. Fitted tools, profile quality, wear, stiffness, load capacity and measured production backlash require physical qualification. Changes to other portions of the selected solids can affect the whole-pair clearance measurement.

## Manufacture and revise the example

```powershell
cadex validate examples/rack-carriage.json
cadex check-report examples/rack-carriage.json working_mesh
cadex export examples/rack-carriage.json rack_shop rack.pdf
cadex package examples/rack-carriage.json shop
cadex verify-package shop --manufacturing
```

The initial pair uses module 1.25 and a 20° pressure angle. The pinion pitch radius is 12.5 mm, rack pitch is 3.926991 mm, face overlap is 6 mm and the equal backlash setting is 0.16 mm. The expected centred normal gap is 0.0751754 mm. The rack slides by the pitch radius times the pinion rotation in radians; advancing the rack by one pitch rotates the pinion by 18°. The single clock spot on the thumbwheel distinguishes its signed rotation. The four bench holes have the same coordinates in both sizes.

Changing the global module to 1.50 updates the rack pitch to 4.712389 mm and pinion pitch radius to 15 mm. The post bore and the tooth indexing move with the drive. Both revisions preserve the T-guide, 0–24 mm working stroke, fence attachment screws and 0.05 mm nominal radial pinion journal clearance. The dowel and slot provide 0.10 mm nominal clearance at either mechanical end beyond the working stroke. The drawing numbers carry the module where the fabricated part changes. Assembly instructions are on RC-100; the rack settings are on RC-202 and the matched pinion settings are on RC-203. [BelMetric SF4X12 drawing](https://belmetric.com/content/A-PDF_Drawings/SF4X12.pdf)

## Independent qualification

```powershell
python scripts/qualify-rack-carriage.py path/to/cadex.exe examples/rack-carriage.json rack-proof --freecad-python "C:/Program Files/FreeCAD 1.0/bin/python.exe"
```

The script issues both modules, checks their manufacturing order inventories, tests guarded changes and writes installed STEP at nine poses. FreeCAD reads the 36 planar rack flanks, 36 cylindrical root rounds and 40 interpolated pinion flanks at each installation, recovers pinion base radius from the flank normals, measures the moving fence and index spot, checks stop and guide clearances and compares every pair of installed solids. The nominal pilot and major-diameter models overlap at the three intentionally threaded interfaces. A half-tooth indexing error deliberately produces material interference and fails the guarded change. An edit past the prescribed stroke also fails. The sample measurements establish static behaviour at the inspected poses. [CLI qualification](../scripts/qualify-rack-carriage.py) · [Independent STEP reader](../scripts/check-rack-step.py) · [Independent PDFs and ordering check](../scripts/check-rack-prints.py)

FreeCAD 1.0 with OCCT 7.8.1 deep-checked all 72 installed solids in the nine-pose development qualification. It measured normal gaps from 0.0751672 to 0.0751753 mm. Across both modules, the largest inferred error in a rack pitch flank or root-fillet centre was below 0.000000001 mm, and the pinion base radii recovered from the working flank normals were within 0.0000121 mm of the analytical value. All 252 paired body comparisons matched the three intended smooth-thread overlaps per installation and zero volume in the other 25 pairs. The deliberate 9° indexing error produced 53.3063 mm³ of solid interference before the revision guard rejected it.
