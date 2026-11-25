# Assemblies

An assembly contains named instances of parts or subassemblies. Reusing a definition produces independent placed occurrences. Its source geometry stays in definition coordinates. An occurrence path such as `upper/disc` follows instance IDs from the selected assembly to a leaf.

## Rigid placement

A free instance accepts a translation in millimetres and an axis-angle rotation in degrees. Rotation acts about the definition origin, followed by translation.

```json
{
  "id": "right_bracket",
  "ref": "bracket",
  "translation": [60, 20, 0],
  "rotation": {"axis": [0, 0, 1], "degrees": 90}
}
```

A mate aligns the source datum of the moving instance with a target datum on another instance. The default for either frame is `origin`. Define named frames on a part or assembly with `datums`. Each frame accepts `origin`, the direction `z` and the perpendicular direction `x`. The engine computes a right-handed Y direction. Supply X explicitly to control rotation about the Z axis.

```json
{
  "id": "pin_L",
  "ref": "locator_pin",
  "mate": {"to": "base", "target": "left_seat", "source": "shoulder"}
}
```

For a part, datum coordinates accept arithmetic expressions using part parameters. A change to the driving geometry and its matching datum propagates through the mate chain on rebuild. Assembly frames accept numeric coordinates.

A mate also accepts a three-component `offset` and an axis-angle `rotation`, expressed in the target datum frame. One mate fully places an instance. The engine resolves forward references and reports missing references or dependency cycles.

## Moving joints

A slider moves along the positive Z axis of its joint frame in millimetres. A revolute joint rotates about that axis, using right-handed degrees. The joint frame is the target datum after the mate offset and fixed rotation. `position` accepts a number or arithmetic expression over parameters on the assembly. Optional `limits` give an inclusive minimum and maximum in the same units. Rebuild reports positions outside these limits.

```json
{
  "id": "slide",
  "ref": "carriage",
  "mate": {
    "to": "track",
    "target": "track_start",
    "source": "slide_axis",
    "joint": {"kind": "slider", "position": "travel", "limits": [0, 84]}
  }
}
```

The rotary slide example combines a T-slot carriage, pivoting arm and fixed stop. At 42 mm travel, the arm can reach the stop halfway through a half-turn. Run the sweep from the repository root.

```sh
cadex sweep examples/rotary_slide.json rotary_slide angle --start 0 --end 180 --steps 4
```

Four intervals produce five poses, including both endpoints. At 90 degrees the nominal intersection volume is 150.796447 mm³. The output gives each pose's bounds, colliding occurrence pairs, volumes, first sampled collision and largest sampled pair overlap. The sampled envelope combines the bounds at those positions. Clearance and collision between those positions require additional analysis. The sweep leaves the project file untouched.

The sweep builds part solids once and recomputes assembly placements and interference at each pose. In a Windows debug build, a 33-pose rotary-slide sweep took 0.85 seconds with part reuse versus 2.37 seconds rebuilding each pose from scratch (medians of three trials). All 33 bounds and contact lists matched. Reproduce the comparison with `cargo test --test motion compare_sweep_timing -- --ignored --nocapture`.

To save a pose, submit a command batch through `cadex apply`.

```json
[{"op":"parameter.set","assembly":"rotary_slide","name":"travel","value":0}]
```

## Bills of materials and interference

```sh
cadex bom examples/fixture.json inspection_fixture
cadex interference examples/fixture.json inspection_fixture
```

The BOM counts installed part definitions and complete purchased units. Use `cadex bom PROJECT ASSEMBLY --physical` to count every geometric part inside supplier assemblies. The interference report gives positive overlapping solid volume in mm³ for each pair of leaves. The CLI threshold is 0.000001 mm³. Face contact gives zero intersection volume. Manufacturing fits still depend on the dimensions and tolerances specified for the mating parts.

## Purchased components

A purchased part or assembly has one ordering identity and normal geometry. The following part uses feature geometry. A part can also use an embedded STEP base. The manufacturer, part number and description are required strings. The optional source URL accepts an absolute HTTP or HTTPS address. CADex retains the supplied reference for offline use.

```json
{
  "id": "dowel",
  "purchase": {
    "manufacturer": "Example Components",
    "part_number": "PIN-4-12",
    "description": "Ground dowel pin, 4 x 12 mm",
    "source_url": "https://catalog.example/pins/PIN-4-12"
  },
  "features": [{"id":"pin","op":"cylinder","diameter":4,"length":12}]
}
```

For a gearmotor, put `purchase` on its assembly. Model the case and output shaft as separate occurrences. The example refers to a case with a named output-axis datum.

```json
{
  "id":"gearmotor",
  "purchase":{"manufacturer":"Example Drives","part_number":"GM-01","description":"Gearmotor"},
  "parameters":{"shaft_angle":0},
  "instances":[
    {"id":"case","ref":"motor_case"},
    {"id":"shaft","ref":"motor_shaft","mate":{"to":"case","target":"output_axis",
      "joint":{"kind":"revolute","position":"shaft_angle"}}}
  ]
}
```

`cadex tree` shows the identity on the definition. The order BOM stops at each purchased assembly occurrence. Two mounted gearmotors count as two ordered units. A shaft installed separately as a spare also gets its own row. The case and shaft inside each gearmotor retain their individual faces, occurrence paths and joint transforms. Quantities group by CAD definition across repeated subassemblies. A derived part can carry its own purchasing identity. An uninstalled reference used as a modelling input contributes zero to the assembly BOM.

A package records ordering identities under `purchased_parts` and `purchased_assemblies` in `manifest.json`. The `vendor_internal_definitions` list identifies definitions used exclusively inside a purchase boundary. The package retains their STEP geometry, and the viewer retains each installed physical leaf. Automatic flat patterns, internal parts lists and cut schedules are omitted for these definitions. The package's `bom/<assembly>.csv` adds manufacturer, part number, description and source URL columns when its assembly contains purchased items. Use the CSV for the assembly being ordered. Subassembly CSVs describe their own included quantities. A BOM query on a single purchased part or assembly returns one unit. A standalone purchased root receives the same one-unit CSV. An all-purchased project can be packaged without component drawings. Automatic flat patterns and structural cut schedules cover fabricated parts.

## Assembly sheets

A drawing may select an assembly using `ref`. Enable `parts_list` to show item number, quantity, part number and description. Item numbers follow the sorted definition IDs in the order BOM. For fabricated parts, numbers and descriptions come from the first matching component drawing's `number` and `title`. Each falls back to the definition ID when the drawing omits that field. A purchased item uses its manufacturer's order number and prints the manufacturer with the description.

Use `exploded` to displace individual occurrences or entire subassemblies in drawing/world axes. The example lifts a group 20 mm and its disc a further 14 mm. The functional assembly's mates, geometry, BOM and interference checks retain their operating positions.

```json
{
  "id": "installation",
  "ref": "inspection_fixture",
  "parts_list": true,
  "overall_dimensions": false,
  "exploded": {"upper": [0, 0, 20], "upper/disc": [0, 0, 14]},
  "balloons": [{
    "path": "upper/disc",
    "point": [0, -11.9, 4],
    "view": "front",
    "offset_mm": [17, -9]
  }]
}
```

For each balloon, use a point on a leaf occurrence's surface, in its part-local coordinates. A leader on any internal leaf of a purchased assembly identifies the enclosing order item. Alternatively supply `world_point` in the assembled coordinate system before applying exploded offsets. The engine checks the anchor against the trimmed solid surface, applies the occurrence placement, projects it into the named view and checks visibility against the tessellated display geometry. Supported views are `top`, `front` and `right`. The two `offset_mm` values move the label on the sheet, positive right and down. Item labels share numbering with the computed parts list.

The complete [inspection fixture](../examples/fixture.json) includes a sectioned base drawing, two locating pins, a machined nest, a removable setup disc and an exploded installation sheet.
