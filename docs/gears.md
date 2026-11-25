# External spur gears

The two-stage tabletop transmission uses an 18-tooth input pinion, a one-piece 36/18-tooth cluster, a 36-tooth output wheel and three fixed journals. Both meshes have module 1.5, a 20° pressure angle and a 40.5 mm centre distance. The upper mesh sits 10 mm above the lower one. One input revolution turns the cluster half a revolution in the opposite direction and the output a quarter revolution in the original direction. [Transmission project](../examples/gear_train.json)

```sh
cadex validate examples/gear_train.json
cadex bom examples/gear_train.json train
cadex sweep examples/gear_train.json train drive --start 0 --end 40 --steps 12
cadex package examples/gear_train.json gearbox-package
```

The package includes six STEP models, a bill of materials and separate shop sheets for the bed, journal, input pinion, compound cluster, output wheel and complete assembly. Three copies of the journal appear in the bill of materials. The section on the compound drawing exposes the through bore, bridge and two toothed faces. The assembly balloons refer to individual occurrences.

For a linear transmission, pair the same pinion with a straight rack and inspect its installed indexing, face overlap and flank clearance. [Rack carriage and manufacturing settings](rack-carriage.md)

## Feature definition

```json
{
  "id": "pinion",
  "op": "spur_gear",
  "teeth": 18,
  "module": 1.5,
  "pressure_angle_deg": 20,
  "width": 6,
  "backlash": 0.24,
  "bore_diameter": 6.04,
  "origin": [0, 0, 0]
}
```

The gear's lower face lies at `origin`. Its axis points along +Z and a tooth centre points along +X. The solid can be joined to previous stock or machined by later features. `teeth`, `module` and `width` are required. Pressure angle defaults to 20°, backlash and bore diameter default to zero, and the origin defaults to [0,0,0]. Numeric fields accept the same parameter expressions as other part features.

| Feature input | Supported range or meaning |
|---|---|
| `teeth` | Integer up to 256. The standard full-depth, zero-shift undercut bound of 2/sin²(pressure angle) sets the lower limit. An 18-tooth pinion satisfies the bound at 20°. |
| `module` | Positive reference diameter per tooth, in millimetres |
| `pressure_angle_deg` | 14.5° through 30°. Use the same angle and module for mating gears. |
| `width` | Positive axial face width in millimetres |
| `backlash` | Total circular backlash at nominal centre distance for a pair of gears using the same setting. Each gear gives up half the value in tooth thickness at the reference circle. The resulting tip and root lands must remain positive. |
| `bore_diameter` | Zero for a solid blank, or a diameter smaller than the root diameter |

Set `gear_data:true` on a part drawing to regenerate notes for each gear feature. The notes report tooth count, module, pressure angle, face width, pitch/base/root/tip diameters and circular tooth thickness at reference pitch. For a compound part, an author can specify tooth indexing between stages using the positive-X datum. These numbers describe the generating features. A subsequent cut into the teeth needs separate drawing and inspection requirements.

## Geometry and phasing

For reference radius **r = mz/2** and pressure angle **α**, the base radius is **r cos α**, the tip radius is **r + m**, and the root radius is **r − 1.25m**. At nominal centre distance this gives radial tip-to-root clearance of 0.25m. These quantities use the standard external gear nomenclature. [KHK gear terms](https://khkgears.net/pdf/gearabc_a1.pdf) · [KHK root clearance](https://khkgears.net/new/gear_knowledge/gear-nomenclature/root-clearance.html)

CADex computes the left and right involute flanks from the base-circle roll parameter. At roll **t**, radius is **rᵦ√(1+t²)** and the polar angle offset from the base-circle tangent is **t − atan(t)**. The flank passes the pitch circle at the specified half-tooth thickness. Each flank uses a cubic spline through 21 samples in roll parameter. Root and tip lands are circular arcs. Below the base circle a radial segment joins the flank to the root land. The exported geometry represents this particular root transition. Commercial hob generation, trochoidal root fillets, cutter protuberance, tip relief, crowning, profile shift, internal gears and helical gears require additional geometry.

The example uses even tooth counts. At the centred-backlash home pose view from +Z, the input angle is 0°, the compound angle is +5° and the output angle is +2.5°. For input displacement θ the other angles are **5° − θ/2** and **2.5° + θ/4**. This is a prescribed displacement relation. Changing gear counts or pressure angle calls for a fresh check of mesh phase, clearances, thrust seats and assembly instructions.

## Validation and manufacturing scope

- A Rust test inspects generated cylindrical face radii and counts the tip and root lands. For the pinion it independently recovers the 27 mm reference diameter from the tooth thickness and the base diameter from the distance to the measured flank normal. The negative test deliberately indexes a tooth against its mate and checks for positive intersecting volume. [Gear tests](../tests/gears.rs)
- Thirteen sampled phases span one whole tooth period in a gear pair. The tests measure the separation of B-rep profile outlines approximated to 0.0003 mm chordal deflection and require agreement within 0.004 mm of the nominal one-sided normal gap. The complete transmission sweep covered both meshes over 40° of input rotation and returned zero colliding poses out of 13.
- FreeCAD independently reopened the exported STEP bodies, counted 18, 36 and 54 tip lands on the driver, output wheel and compound respectively, and found seven solids in the assembled STEP. Nine B-rep minimum-distance queries on the exported gear pair gave 0.11276254 to 0.11276285 mm over one tooth period. The nominal centred-flank clearance from the 0.24 mm circular backlash is 0.112763 mm. These checks use the exported geometry and a separate CAD runtime.
- The example is a gravity-retained, hand-turned demonstrator. Its acetal wheels turn on steel posts bonded into a machined aluminium bed. The dimensional checks establish nominal geometry and discrete clearances. Production gear quality, wear life, torque capacity, high-speed operation and tolerance-stack performance need process-specific qualification. The example has not undergone physical fabrication or load testing.
