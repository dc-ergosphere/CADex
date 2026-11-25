# Threaded parts and installed interfaces

CADex supports explicit thread designations on smooth cylindrical bores and shafts, and a `helical_thread` solid feature for geometry that must carry the thread into STEP. A smooth-envelope design can carry the thread designation and full-thread extent on the project, shop drawing and setup chart.

## Make a helical solid or tap a mating part

A `helical_thread` builds a filled, single-start screw form with two equal straight flanks and flat crest and root lands. The example defines a 3.5-turn right-hand external thread on the positive X axis. An ordinary feature union attaches it to a journal.

```json
{
  "id": "lead_thread", "op": "helical_thread",
  "origin": [12, 0, 0], "axis": [1, 0, 0], "phase_direction": [0, 1, 0],
  "major_diameter": 5.94, "minor_diameter": 4.78,
  "length": 3.5, "pitch": 1, "crest_width": 0.125,
  "root_width": "1-0.125-(5.94-4.78)/sqrt(3)", "hand": "right"
}
```

The widths are axial distances in a section through the axis. Each flank projects `(pitch-crest_width-root_width)/2` along the axis. For a 60° included angle, set `root_width = pitch-crest_width-(major_diameter-minor_diameter)/sqrt(3)`. Both flats and the two remaining flanks require positive widths. One feature supports up to 1000 turns, including a partial last turn. Planar end cuts occur at stations zero and `length`. Reliefs, entry chamfers and tooling runout can be separate features.

At the start plane, the middle of the crest points along `phase_direction` rotated by `phase_deg` about the positive axis. The angle defaults to zero. A right-hand crest advances along the axis by one pitch for each positive revolution. Specify `"hand":"left"` to reverse the advance. Supply a perpendicular `phase_direction` when clocking a pair. Its default is the projection of global +X onto the start plane, or +Y when the absolute X component of the unit axis exceeds 0.99.

To tap a body, set `"mode":"cut"` and use the dimensions of the **space** occupied by the cutter. Its major diameter creates the female root, and its minor diameter creates the female crest. Clock its deep groove to receive the male crest, and give their flanks clearance. For right-hand, parallel axes, an axial separation `s` between their start planes requires a positive `360*s/pitch` degree change to the cutter's starting phase. A nonrotating nut can then advance a distance `d` while the axially fixed screw rotates `-360*d/pitch` degrees.

## Mark the surface and full-thread interval

Add a `threads` array to a part. Coordinates and millimetre dimensions accept the part's parameter expressions. Each ID is local to its part.

```json
{
  "id": "clamp_lh",
  "kind": "internal",
  "origin": [80, 12, 24],
  "axis": [0, 0, -1],
  "surface_point": [83.4, 12, 15],
  "nominal_diameter": 8,
  "modeled_diameter": 6.8,
  "pitch": 1.25,
  "hand": "left",
  "class": "6H",
  "full_thread_start": 1,
  "full_thread_length": 12
}
```

For an internal thread, `origin` is the measured centre of the opening, and `axis` points into the bore. For an external thread, use the centre of the flat tip and point the axis toward the shank. A stud can have a coaxial conical lead chamfer. `surface_point` must lie strictly between the ends of the threaded cylindrical wall. The complete circumference must exist through the marked wall. A cross-drilled or interrupted wall requires another engineering representation.

All full-thread depths are measured from `origin` along `axis`. The example starts its full thread 1 mm below the face and ends at 13 mm. The tap drill can extend farther. CADex checks the selected cylinder's diameter, material side, axis, complete circular ends and axial extent. It traces the internal bore through adjacent shoulders, chamfers, pilot stages and its blind floor, drill tip or through exit. It rejects overlapping thread specifications on the same cylindrical interval.

Use 4H, 5H, 6H, 7H or 6G for an internal class and 4h, 6h, 6g, 6f or 6e for an external class. Class, hand and pitch are manufacturing declarations. A smooth nominal model cannot establish flank form, actual pitch diameter, measured thread tolerance or whether a gauge passes. The declaration checks the modeled external major diameter or the modeled internal pilot against its cylinder. The authored diameters, cutter and class must also suit the process. The supported class names follow ISO's published scope. [ISO 965-6:2025](https://www.iso.org/standard/86908.html)

## Check a bolted assembly

`cadex threads PROJECT OBJECT` lists the threads in part coordinates or in installed assembly coordinates. `--occurrence PATH` selects one root-relative leaf, including nested components. A part takes its own declarations. A derived part can reuse another part's nominal shape and specify its own process, such as opposite-handed threading.

Define an ordinary project check for the installed pair. All distances are in millimetres and the angular limit is in degrees.

```json
{
  "id": "installed_lh",
  "ref": "vacuum_fixture",
  "metric": "thread_interface",
  "internal": {"occurrence":"base", "thread":"clamp_lh"},
  "external": {"occurrence":"screw_lh", "thread":"shank"},
  "minimum_engagement": 7,
  "minimum_bottom_clearance": 3,
  "maximum_axis_offset": 0.01,
  "maximum_axis_angle": 0.05
}
```

Each located thread uses the selected cylinder’s native axis and the measured centre of its terminal ring. The check compares hand, pitch and nominal diameter. It requires opposing thread-definition directions on the same installed axis. The angular calculation uses both the axis dot product and cross product. The lateral check uses the larger axis deviation at either end of the declared external full-thread segment. Default maximum deviations are 0.00001 mm and 0.0001°. The measured `projected_engagement_mm` is the overlap of the two complete thread intervals projected onto the internal axis. The other criteria must pass before that overlap qualifies the interface.

For a blind drilled hole, `axial_floor_to_tip_mm` measures from the stud's physical flat tip centre to the bottom of the bore on its axis. `blind_or_reduction_clearance_mm` is the conservative clearance to the first reduction below the tapped pilot diameter or to the flat floor. On a pointed bore, this usually ends where the conical drill point begins. A through bore with no downstream reduction gives an empty bottom clearance. A negative clearance records penetration beyond the usable limit. When the stud is tilted, the conservative check includes the major-radius projection beyond its tip centre.

Inspect failed requirements with `cadex check-report` and rerun `validate` after revision. Nominal shaft material and the smaller tapping bore overlap inside an intended threaded pair in an ordinary solid-interference report. The interface check preserves that raw geometry. Strength, preload, tightening torque, fatigue, sealing and cutter access require separate engineering.

## Shop documentation

A part drawing callout can name its own thread with `{"view":"top","thread_ref":"clamp_lh","offset_mm":[0,30]}`. Its leader snaps to the projection of the verified surface witness. Choose a view that shows the witness on an actual projected edge. The label gives the metric designation, hand for a left-hand thread, full-thread length and starting station. A standard right-hand designation omits the LH suffix.

A machining setup that measures the declared internal opening from its specified entry side adds the designation and full extent to the indexed PDF table. The CSV adds `thread` records with the same hole label and coordinate frame. Its additional columns record the source thread ID, designation, nominal diameter, pitch, hand, class, full-thread start, full-thread length and modeled cylinder diameter. An ordinary hole without an authored thread stays a measured geometric hole. Package manufacturing verification compares emitted thread records with the selected part's source declarations.

## Bench fixture example

The bundled `vacuum-fixture` model contains a machined fixture base with a circular plenum and side passage, a removable face gasket, a bolted shoe and distinct right- and left-hand slotted clamp screws. The project sources the M8 × 1.25 designations and 6H/6g convention, and records the Ø6.8 nominal tapping hole from the toolmaker's catalogue. Geometry and all other example dimensions are fixture-specific. The workholding example carries no pressure or holding-force rating. [ISO 965-2:2024](https://www.iso.org/standard/87890.html) · [Gühring technical catalogue, ISO metric tapping holes](https://guhring.com/Catalogs/CatalogPDF/cd2235c8-4be9-44e4-8570-cd952bd6b97a)

Use the public commands below after saving the example's result as `fixture.json`.

```text
cadex threads fixture.json vacuum_fixture --occurrence screw_lh
cadex check-report fixture.json installed_lh
cadex hole-map fixture.json tap_setup --pdf taps.pdf --csv taps.csv
cadex export fixture.json vacuum_fixture installed.step
cadex package fixture.json shop
cadex verify-package shop --manufacturing
```

The nominal 8 mm shoe gives each screw 9.5 mm of full-thread overlap and 7 mm of clearance to the end of the full-diameter drilled section. Increasing shoe thickness to 10 mm moves the screw tips out 2 mm and reduces overlap to 7.5 mm. A 15 mm shoe fails the documented 7 mm engagement minimum.

## Inspect mating material on a line

Use `material-line PROJECT ASSEMBLY FIRST SECOND --from X Y Z --to X Y Z` to intersect a finite, directed probe with two installed B-reps. The coordinates and all reported stations are in millimetres. Each returned interval lists the occurrence paths occupying it. An empty list indicates free space. Two owners indicate common material. The calculation classifies the interiors between trimmed-face crossings with a resolution of 0.0000001 mm; offset a probe that follows a face. The result describes this line only. For the minimum distance over both solids use `clearance`.

```sh
cadex material-line examples/xy-stage-threaded.json xy_stage spindle slide/block --from 24.19 2.320948 22.34 --to 35.81 2.320948 22.34
```
