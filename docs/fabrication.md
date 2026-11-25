# Rectangular tube fabrication

For round stock formed along a 3D path, the `bent_tube` feature and `bend-schedule` command produce tangent runs, bend rotations and developed cut lengths. [Smoothly bent round tube](tube-routing.md)

Use a `tube_member` as the first feature of a part to define a straight rectangular hollow-section saw blank. The tube axis is local +X. The section occupies Y from zero to `width` and Z from zero to `height`. Subsequent features can machine holes, pockets or other details into the blank. Define each cut piece as a part, then place as many occurrences as needed in the assembly.

```json
{
  "id": "rail",
  "material_id": "tube_steel",
  "features": [{
    "id": "saw_blank",
    "op": "tube_member",
    "width": 50,
    "height": 40,
    "wall": 3,
    "outside_radius": 6,
    "length": "frame_length",
    "start_miter_deg": 0,
    "end_miter_deg": 0
  }]
}
```

Enter the measured or specified outside corner radius when modelling commercial tube. The default is twice the wall thickness. Internal corner radius is the outside radius less the wall thickness, with zero as the lower limit. The engine requires positive wall thickness, an open inner section, and straight flats between adjacent corners.

## Saw settings and cut list

Length measures between the two cut planes at Y = width / 2. Both cut planes are parallel to Z. Zero degrees makes a square end. Viewed from above, a positive angle moves the plane in the +X direction as Y increases. For example, a 600 mm centreline member 50 mm wide with +45° and −30° ends has a 639.434 mm overall X extent. Both angles use the same axis convention at both ends.

```sh
cadex cut-list examples/welded_frame.json machine_frame
cadex mass examples/welded_frame.json machine_frame
cadex package examples/welded_frame.json frame-package
```

The cut list groups every leaf member occurrence by part definition. Rows include the drawing mark, quantity, material, section size, radii, centreline length, blank's full X extent, saw angles and total blank length. The package writes these rows to `cuts/<assembly>.csv` for each assembly containing members. Machining a vent or trimming a feature after the stock operation preserves the original saw instruction. Purchasing lengths require separate allowance for saw kerf, scrap and bar nesting.

## Welded frame qualification

The [welded frame project](../examples/welded_frame.json) contains four side rails, four cross rails and four vented posts. Three cut drawings and two weldment drawings specify member orientation, tolerances, fit-up gaps, weld locations, fillet leg sizes, weld lengths and inspection dimensions. W1 leaders locate the cross-rail welds, and W2 leaders locate the all-around post welds.

| Nominal envelope | Side rail cut, 4 pieces | Cross rail cut, 4 pieces | Post cut, 4 pieces | Combined blank length | Modelled steel mass |
| --- | ---: | ---: | ---: | ---: | ---: |
| 600 × 400 × 250 mm | 600 mm | 300 mm | 170 mm | 4280 mm | 13.4543 kg |
| 720 × 460 × 250 mm | 720 mm | 360 mm | 170 mm | 5000 mm | 15.8893 kg |

Changing just the project length and width regenerates the component solids, placements and cut list. The qualification measures a witness point against both actual trimmed faces at each of 16 mating joints, checks for unintended overlapping volume, and measures the assembled envelope. It independently computes mass using the rounded outer and inner section areas, 7850 kg/m³ material density and the material removed by eight post vents. This mass covers the modelled tube material. Deposited weld metal is outside the mass calculation.

Both configurations produced STEP models, PDFs, SVGs, BOMs and cut CSVs through the normal CLI. A separate test compares an obliquely cut solid's measured extents and volume with independent section and saw-plane calculations. Run `cargo test --test fabrication` to repeat the geometry, revision and drawing checks.
