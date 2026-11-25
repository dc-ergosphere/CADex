# Part modeling

A part defines one connected solid. Its feature list rebuilds from top to bottom. All lengths use millimetres and all input angles use degrees. A parameter is a named number. Numeric feature fields accept a number or an expression over the part's parameters with parentheses and the operators `+`, `-`, `*`, and `/`.

Expressions also support `abs(x)`, `sqrt(x)`, `min(a,b,...)`, and `max(a,b,...)`. `sin(degrees)`, `cos(degrees)`, and `tan(degrees)` return dimensionless ratios. `asin(ratio)`, `acos(ratio)`, `atan(ratio)`, and `atan2(y,x)` return degrees. The two coordinates of `atan2` must use the same unit. Keep dimensions consistent when adding values or comparing arguments to min/max. The expression evaluator operates on numeric values and does not track physical unit types. A bare identifier always denotes a parameter, so a parameter named `sin` still works. Function calls require parentheses.

```json
{
  "id": "plate",
  "parameters": {"width": 100, "height": 60, "thickness": 8, "inset": 10},
  "features": [
    {"id": "blank", "op": "box", "size": ["width", "height", "thickness"]},
    {"id": "mount", "op": "holes", "diameter": 6.6, "centers": [
      ["inset", "inset", 0], ["width-inset", "inset", 0],
      ["inset", "height-inset", 0], ["width-inset", "height-inset", 0]
    ]}
  ]
}
```

## Solid features

Give each feature a unique `id`. A primitive fuses onto existing material by default. Set `"mode": "cut"` to subtract its volume. Each boolean must change material and leave one solid.

### Derived parts and linked cutters

Set `source.ref` on a part to use another part's finished solid as its initial stock. Add a `linked_solid` feature to use another part as an additive tool, a cutter, or an intersection mask. A source or tool can specify a local-axis rotation about its definition-space origin followed by a translation in the receiving part's coordinates. Each field accepts the receiving part's parameters.

```json
{
  "id":"machined_carrier",
  "source":{"ref":"carrier_blank","rotation":{"axis":[0,0,1],"degrees":90},"translation":[30,0,0]},
  "features":[
    {"id":"pocket","op":"linked_solid","ref":"pocket_tool","mode":"cut","translation":[25,6,0]}
  ]
}
```

Use `add`, `cut`, or `intersect` for `mode`. Intersection keeps the volume shared by the current stock and the tool. A linked feature can seed a pattern. The current part's datums and material stay independently defined. A project rebuild resolves master and tool parts first, regardless of declaration order. Revisions propagate through nested references. Linked definitions share the source project's embedded STEP data. Missing references and dependency cycles identify the affected part IDs.

Each new feature and imported base passes native Open CASCADE checks for positive oriented volume, shell closure, valid topology, and self-interference. Error messages identify the part and the first failed feature. These checks use the kernel's geometric tolerances. Dimensional conformance requires measurements or explicit design checks.

Keep the model near its local origin. Coordinate input is rejected when spacing between representable floating-point coordinates exceeds the kernel's 0.0000001 mm geometric tolerance. A part can be positioned separately in an assembly.

| Operation | Feature fields | Geometry |
|---|---|---|
| `box` | `size: [x,y,z]`, optional `origin` | Rectangular prism extending along positive world axes from its minimum corner |
| `cylinder` | `diameter`, `length`, optional `axis`, `origin` | Starts at the base center and extends along the specified direction |
| `cone` | `base_diameter`, `end_diameter`, `length`, optional `axis`, `origin` | Tapered solid with a circular section at each end, either end may have zero diameter |
| `sphere` | `diameter`, optional `origin` | Sphere centered at the origin |
| `extrude` | `profile`, `length`, optional `plane`, `origin` | Signed distance along the sketch plane's normal |
| `revolve` | `profile`, optional `angle`, `origin` | Revolves a section around local +Z, default 360°. Coordinates follow local X and Z. Draw on either side of the axis. The contour can touch the axis |
| `loft` | `sections`, optional `ruled` | Passes through two or more ordered sections. Each section supplies a single `profile` contour and optional `origin` and `plane`. Set `ruled` to connect adjacent sections with straight generators |
| `sweep` | `profile`, `path`, optional `plane`, `origin`, `orientation` | Sweeps a closed contour along a spatial chain. Place the section at the start of the path. Orientation accepts `torsion` (Frenet frame, default), `fixed`, or a three-component up direction |

Origins default to `[0,0,0]` and axes default to `[0,0,1]`. Sketch planes can be `XY` (normal +Z), `XZ` (normal −Y), `YZ` (normal +X), or an object with perpendicular three-component `x` and `y` direction vectors.

## Sketch contours and paths

- A polygon is an array of ordered `[u,v]` vertices. The final edge closes automatically.
- A circle is `{"diameter":10,"center":[3,4]}`. The center defaults to the sketch origin.
- A chain describes each segment using its endpoint. For example, `{"start":[0,0],"segments":[{"to":[20,0]},{"via":[25,5],"to":[20,10]},{"to":[0,10]}]}` has a three-point circular arc between two straight edges. The sketch closes to its start. A segment may use a `spline` array of intermediate interpolation points in place of `via`.
- An extrusion or revolution may have voids. Supply `{"outer":<contour>,"holes":[<contour>,...]}` as its profile.
- A sweep's `path` uses the chain syntax with three-component world coordinates and stays open at its last endpoint.

## Dimension-driven sketches

Supply a named point map and geometric constraints to solve a planar polygon. Point coordinates are initial guesses. The loop gives the resulting boundary order. For a curved profile, use named lines and radius-driven arcs joined by tangent constraints. [Constrained lines and circular arcs](curved-sketches.md)

This rectangle changes size when the part's `w` and `h` parameters change.

```json
{
  "sketch": {
    "points":{"a":[0,0],"b":[20,0],"c":[20,10],"d":[0,10]},
    "constraints":[
      {"kind":"fix","point":"a","at":[0,0]},
      {"kind":"horizontal","a":"a","b":"b"},
      {"kind":"vertical","a":"b","b":"c"},
      {"kind":"horizontal","a":"c","b":"d"},
      {"kind":"vertical","a":"d","b":"a"},
      {"id":"width","kind":"delta_x","a":"a","b":"b","value":"w"},
      {"id":"height","kind":"delta_y","a":"a","b":"d","value":"h"}
    ]
  },
  "loop":["a","b","c","d"]
}
```

| Constraint | Fields | Meaning |
|---|---|---|
| `fix` | `point, at` | Lock both coordinates |
| `coincident`, `horizontal`, `vertical` | `a,b` | Equal points, equal Y, or equal X |
| `delta_x`, `delta_y`, `distance` | `a,b,value` | Signed displacement from a to b along one axis, or their positive separation |
| `midpoint` | `point,a,b` | Place the point midway between a and b |
| `parallel`, `perpendicular`, `equal_length` | `a,b,c,d` | Relate segment a→b to c→d |
| `angle` | `a,b,c,d,value` | Signed angle from a→b to c→d, in degrees |

The solver reports the remaining local degrees of freedom, Jacobian rank, and residual per constraint. An optional constraint `id` names its residual. Complex sketches can have several solutions, so supply guesses near the intended configuration. A fully constrained result is required for building by default. Set `allow_underconstrained` on a contour to use the solver's current solution for its free coordinates. An unsatisfied sketch always fails the build.

### Driving a closed four-bar

The [four-bar example](../examples/four-bar.json) uses expressions to close a linkage with one input angle and three moving links. The crank locates its wrist at B. The fixed rocker pivot is D. The coupling pin C must lie one coupler length from B and one rocker length from D. The assembly computes C as the upper intersection of these two circles. The coupler and rocker then follow angles calculated by `atan2`. Their geometry carries a 4 mm pin and 4.1 mm bore at the closing joint. The assembly verifies the resulting 0.05 mm radial gap.

```sh
cadex validate examples/four-bar.json
cadex sweep examples/four-bar.json four_bar crank_angle --start 0 --end 120 --steps 12
```

Changing the input angle or link lengths rebuilds this assembly branch. For the supplied lengths, sweeping far enough past 120° separates the two circles and produces a negative square-root argument. The sweep reports the first unreachable sampled pose. Four-bar closure here is an authored kinematic relationship. A general closed-chain mechanism may need a different set of relationships or a numerical constraint solver.

## Machining features

- `holes` accepts `diameter`, a list of three-component `centers`, and optional `axis` and `depth`. A through hole (default) spans the entire part along that axis. A numeric depth starts a flat-ended bore at the given center and cuts along the axis.
- Add `"counterbore":{"diameter":10,"depth":4}` or `"countersink":{"diameter":10,"angle":90}` to a hole feature to cut a recess at each listed center. Place the centers on the entry face and point the axis into the stock. The countersink angle is the full included angle. A blind pilot's depth is measured from the entry plane.
- `chamfer` takes `distance` and `edges_at`. `fillet` takes `radius` and `edges_at`. Each selector is a three-component point on exactly one edge of the current solid. Use an interior point of the edge so a subsequent feature can continue to identify it after the part is revised.
- `shell` uses signed wall `thickness`. A negative value puts the wall inside the original envelope. Select the faces to open with `open_faces_at`, an array of points that each touch one face. Omitting the array produces an enclosed cavity.

## Patterns and mirror

A pattern references an earlier solid primitive, profile feature, or hole group by its feature `id`. It repeats the original addition or cut against the current material. Through holes span the stock at each new position. Set `count` to the total number of instances, including the original.

| Operation | Inputs | Placement |
|---|---|---|
| `linear_pattern` | `source`, `count`, `step:[dx,dy,dz]` | One step vector between adjacent copies |
| `circular_pattern` | `source`, `count`, optional `axis`, `origin`, `angle_step` | Right-hand rotation about the given axis. Default angle step is 360° divided by count |
| `mirror` | `source`, `normal`, optional `origin` | One reflected copy across the named plane |

For a six-hole bolt circle on a flange, place a single hole at the pitch radius and pattern it about the flange axis.

```json
[
  {"id":"flange","op":"cylinder","diameter":80,"length":10},
  {"id":"first","op":"holes","diameter":6,"centers":[[24,0,10]],"axis":[0,0,-1],
   "counterbore":{"diameter":10,"depth":4}},
  {"id":"circle","op":"circular_pattern","source":"first","count":6}
]
```

## Folded sheet and flat DXF

The `bent_strip` operation builds a constant-width strip with parallel bends. Define each straight leg by its tangent-to-tangent length. The first leg runs along +X, the width runs along +Y, and the starting lower face is at the origin's Z coordinate. Positive bend angles turn toward local +Z on the first bend. Each following signed bend turns through the specified change in heading. Place `origin` to shift the folded part.

```json
{
  "id":"joggle",
  "parameters":{"gauge":2},
  "features":[{
    "id":"fold","op":"bent_strip",
    "width":30,"thickness":"gauge","inner_radius":3,"k_factor":0.35,
    "legs":[20,12,16],
    "bends":[90,{"angle":-90,"inner_radius":5,"k_factor":0.45}],
    "punches":[{"leg":2,"along":6,"across":14,"diameter":3}]
  }]
}
```

Give each bend a signed angle below 180° in magnitude. It inherits the strip's inner radius and K-factor or supplies its own values. Each straight leg can carry circular through-punches. Number legs from 1. Measure `along` from the start tangent of that leg and `across` from the Y=0 side. Punches must fit inside their specified leg.

The developed length adds the straight lengths and each bend allowance, computed as `abs(angle_radians) × (inside_radius + K × thickness)`. Use a K-factor for the material, tooling, gauge and bend process. K sets the developed length. The folded B-rep uses the specified inner and outer bend radii, so its geometric volume agrees with developed blank area times thickness when K is 0.5. [SOLIDWORKS bend allowance convention](https://help.solidworks.com/2021/english/SolidWorks/sldworks/c_K_Factor.htm)

The flat report identifies the straight blank envelope, net blank area, punched centers, bend zone extents, centerline positions, angles and directions. The millimetre DXF places the closed perimeter and circles on `CUT`, full-width centerlines on `BEND_UP` and `BEND_DOWN`, and the numbered bend schedule on `NOTES`. Bend numbering follows the path along the strip. Forming sequence and tooling clearance require process planning. Flat export currently covers a standalone strip with its own punches. It rejects additional solid features without a developed mapping.

For a rectangular web carrying one to four straight edge flanges, use `flanged_tray`. It supports bend reliefs and circular or obround through-piercings in the web and straight flanges. [Formed enclosure and flat DXFs](flanged-trays.md)
