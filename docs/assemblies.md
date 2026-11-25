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

## Clearance through a slider's travel

Add a named requirement to the project's `checks` array to verify a minimum gap over a continuous interval. This example covers 20 mm of take-up travel between a shaft and a guard.

```json
{
  "id": "takeup_guard_gap",
  "ref": "conveyor",
  "metric": "travel_clearance_mm",
  "first": "takeup/shaft",
  "second": "guard",
  "travel": {"slider": "takeup", "from_mm": 0, "to_mm": 20},
  "minimum_mm": 0.5,
  "max_evaluations": 257
}
```

`first` and `second` name distinct leaf occurrences relative to `ref`. `slider` is the installed occurrence carrying the slider mate. For a nested stage it might be `left_station/takeup`. `from_mm` and `to_mm` are absolute joint coordinates, in increasing order and inside any joint limits. `minimum_mm` must be positive. These three dimensions accept numbers or expression objects such as `{"expr":"usable_stroke"}` in the checked assembly's parameter scope.

The checker positions that one physical joint with the parts, datums, design parameters and other joint coordinates held at the project's pose. The moving leaf can sit inside the slider subassembly or on an instance mated to its moving chain. The other leaf must stay fixed. Other installations of the same subassembly stay at their own poses. Revolute drives, arbitrary parameter sweeps and pairs that both move or both stay fixed are outside this check's scope. For coupled motion use `sweep` and specify how finely to sample the driving parameter.

At each tested position CADex measures minimum distance and overlap on the placed solids. It resolves the slider axis from the declared mate frames. For a joint displacement of L mm the relative displacement is L mm, so the distance between the solids can change by at most L mm. Given endpoint distances d₀ and d₁, the entire interval therefore has clearance at least (d₀ + d₁ − L) / 2, less the reported measurement margin. CADex subdivides the least proven interval first. The margin includes the maximum stored topology tolerance of each solid, 0.000001 mm for the native distance calculation, and floating-point rounding at the model's scale. The certificate concerns nominal B-rep geometry at that numerical precision. Manufacturing variation requires its own allowance in the model or the required gap.

Use `cadex check-report PROJECT takeup_guard_gap` to inspect a requirement. The report includes the world axis, range, evaluation count, interval lower bound and closest observed position with world-space witness points. The observed minimum can exceed the true minimum between evaluated poses.

| Status | Interpretation |
| --- | --- |
| `certified` | The lower bound covers the entire prescribed range and meets the required clearance. |
| `failed` | A measured pose violates the gap beyond the measurement margin, or the solids have overlapping volume. |
| `indeterminate` | A remaining interval straddles the requirement when the evaluation budget or floating-point subdivision limit is reached. Review the interval and the margin. A larger budget can resolve some cases. |

`max_evaluations` counts both endpoints and defaults to 257. `validate`, `apply` (including `--preview`) and `package` require a certificate. On failure those commands exit nonzero and include a structured `check` field alongside the error, so a rejected preview still exposes the proposed geometry's witnesses. `check-report` completes successfully when it can inspect a requirement. Read its `result.status` for the outcome. Invalid paths, malformed checks and unsupported motion produce command errors.

## Clearance over two independent slider coordinates

Use `workspace_clearance_mm` when the two sliders can occupy any combination of their coordinates. Supply `travels` with two entries, each containing a physical occurrence path, `from_mm` and `to_mm` as in the one-slider check. A stage can have a second slider inside the moving carriage of the first. The two leaves may also ride different carriages. CADex resolves both world axes at the installed pose and translates each leaf with the joints that carry it. A translation shared by both leaves cancels in their relative separation.

The checker measures the native solids at the centre of each examined rectangle. It derives a lower clearance bound from the centre distance and the farthest possible relative translation to a corner. An independent bound uses the separation between the enclosing solid boxes over that rectangle. Both include the reported numerical margin. CADex subdivides the least proven rectangle until the required gap holds across the entire workspace, it measures a violation, or the evaluation budget runs out. The default budget is 1,025 native distances. The report includes the closest measured world-space witnesses, the two physical coordinates, the global lower bound and the least proven rectangle.

The supplied stage check covers both the upper instrument slide against the lower machine bed and the slide against its own upper bed. The latter pair travels together in X. The selected travels operate on installed slider mates. Geometry, other joint coordinates and any spindle rotations stay at the authored pose for this check. [XY stage check batch](../examples/inspect-stage-workspace.json)

```sh
cadex apply stage.json examples/inspect-stage-workspace.json
cadex check-report stage.json instrument_slide_to_base
```

## Clearance through a revolute joint's travel

A physical revolute mate can carry a selected leaf through a continuously certified angular sector. The check handles nested datums and keeps other installed coordinates fixed. [Rotary clearance](rotary-clearance.md)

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
