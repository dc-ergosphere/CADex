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

The BOM counts leaf part definitions across the complete instance tree. The interference report gives positive overlapping solid volume in mm³ for each pair of leaves. The CLI threshold is 0.000001 mm³. Face contact gives zero intersection volume. Manufacturing fits still depend on the dimensions and tolerances specified for the mating parts.

## Purchased components

A purchased part has a normal feature model or embedded STEP base and one ordering identity. Put the following object on its part definition. The manufacturer, part number and description are required strings. The optional source URL accepts an absolute HTTP or HTTPS address. CADex retains the supplied reference for offline use.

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

`cadex tree` shows the identity on the part. `cadex bom` includes it on the corresponding assembly leaf row. Quantities group by CAD part definition across all installed occurrences, including repeated subassemblies. A derived part can carry its own purchasing identity. An uninstalled reference used as a modelling input contributes zero to the assembly BOM.

A package records purchased definitions in `manifest.json` under `purchased_parts`. The package's `bom/<assembly>.csv` adds manufacturer, part number, description and source URL columns when its assembly contains purchased leaves. Use the CSV for the assembly being ordered. Subassembly CSVs describe their own included quantities. A BOM query on a single purchased part returns one unit. A standalone purchased root receives the same one-unit CSV. An all-purchased project can be packaged without component drawings. Automatic flat patterns and structural cut schedules cover fabricated parts.

## Assembly sheets

A drawing may select an assembly using `ref`. Enable `parts_list` to show item number, quantity, part number and description. Item numbers follow sorted leaf definition IDs. For fabricated parts, numbers and descriptions come from the first matching component drawing's `number` and `title`. Each falls back to the definition ID when the drawing omits that field. A purchased part uses its manufacturer's order number and prints the manufacturer with the description.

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

For each balloon, use a point on a leaf occurrence's surface, in its part-local coordinates. Alternatively supply `world_point` in the assembled coordinate system before applying exploded offsets. The engine checks the anchor against the trimmed solid surface, applies the occurrence placement, projects it into the named view and checks visibility against the tessellated display geometry. Supported views are `top`, `front` and `right`. The two `offset_mm` values move the label on the sheet, positive right and down. Item labels share numbering with the computed parts list.

The complete [inspection fixture](../examples/fixture.json) includes a sectioned base drawing, two locating pins, a machined nest, a removable setup disc and an exploded installation sheet.
