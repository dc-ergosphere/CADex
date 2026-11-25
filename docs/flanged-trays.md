# Rectangular flanged sheet metal

`flanged_tray` forms one rectangular sheet into a web with up to four independent edge flanges. The formed part has cylindrical inside and outside bend surfaces. Its developed DXF and bend schedule come from the same dimensions. The enclosure example combines a four-sided chassis and a removable formed lid. [Editable enclosure](../examples/instrument-enclosure.json) · [Depth change order](../examples/deepen-enclosure.json)

```json
{
  "id": "form", "op": "flanged_tray", "web": [80, 55],
  "thickness": 1.5, "corner_relief": 2.5, "inner_radius": 3, "k_factor": 0.42,
  "flanges": [
    {"edge": "y_min", "leg": 16, "angle": 90},
    {"edge": "x_max", "leg": 12, "angle": -60, "inner_radius": 2}
  ],
  "punches": [
    {"face": "web", "center": [18, 20], "diameter": 5},
    {"face": "y_min", "center": [40, 8], "slot": [12, 3], "along": "u"}
  ]
}
```

## Geometry and datums

All length inputs are millimetres. `web: [W, D]` measures the untrimmed tangent rectangle. Local X runs from 0 to W and local Y runs from 0 to D. The lower surface of the web lies at Z=0. The marked surface lies at Z=thickness. The optional part-local `origin` translates the formed part, including reported formed witnesses. Flat coordinates always use the untrimmed web minimum as (0, 0). They may be negative.

| Field | Physical meaning |
| --- | --- |
| `edge` | `x_min` left, `x_max` right, `y_min` front, `y_max` rear, viewed from +Z with +Y up. Each side may appear once. |
| `leg` | Straight length from the completed bend tangency to the flange’s free edge. |
| `angle` | Signed rotation from the web’s outward continuation. +90 raises the leg toward +Z. −90 lowers it toward −Z. An acute rotation slopes outward. Beyond 90° the free end returns toward the web’s footprint. |
| `inner_radius` | Inside surface radius after forming. The outer surface radius is the inside radius plus sheet thickness. Each flange can override the feature default. |
| `k_factor` | Neutral-axis offset from the inside surface divided by thickness. May also be overridden on each flange. |
| `corner_relief` | Side length of the square removed from the web at the end of each formed edge. A corner shared by two flanges receives one notch. Every flange ends this far short of the adjacent edge. A corner between two untouched edges stays intact. |

At a 90° up bend, the wall's inside plane is R beyond the web tangent and the outside is R+t beyond it. The free edge stands at Z=t+R+leg. At a 90° down bend, the free edge stands at Z=−R−leg and the marked face is on the outside of the bend. Each 90° pair on opposite edges increases the external width or depth by 2(R+t) when their radii are equal.

Web punch coordinates `[u,v]` equal `[X,Y]`. Along an X-minimum or X-maximum flange, u increases with Y. Along a Y-minimum or Y-maximum flange, u increases with X. Its zero is the original untrimmed web minimum. Flange v runs from the completed bend tangent toward the free edge. A hole has a diameter. An obround has `slot: [overall_length, width]`, two semicircular ends and `along: "u"` or `"v"`. Edge piercings lie normal to their own formed plane. The schedule gives each flange's u, outward and formed v direction vectors.

The supported geometry has 1–4 straight bends. Stock thickness and inside radii must be positive, corner relief and straight legs must each be at least one stock thickness, and the angle magnitude must exceed 0.0001° and be at most 135°. K is between 0 and 1. The flat contour must have positive lengths between relieved corners. Overlapping piercings, cuts across a bend or free edge, and contacting returned flanges fail validation. Additional machining or imported geometry on the same part lacks a developed mapping and fails the strict manufacturing audit. Use a shop coupon to determine K, minimum flange length, radius and springback with the actual stock, die opening and tooling. Brake/tool access and deformation around a pierced feature need first-article confirmation.

## Cutting and forming

Each bend adds `abs(angle_radians) × (inner_radius + K × thickness)` to the neutral developed length. The bend centerline lies halfway between the two tangent lines in the flat. Each developed flange extends a further straight leg. B1, B2 and subsequent numbers follow the order of the input flange array. The order identifies the bends. The shop selects the brake sequence.

Use `cadex flat PROJECT PART FEATURE --dxf output.dxf` to obtain a 1:1 millimetre DXF and a JSON report on standard output. The `CUT` layer contains one closed outer contour and all round/obround piercings. `BEND_UP` and `BEND_DOWN` locate the bend centerlines. `NOTES` identifies the marked face, blank dimensions, bends and directions. Select only CUT when generating the cutting path. During packaging, the DXFs and machine-readable schedules appear in `flats/`.

The schedule includes the cut envelope, net metal area, total cut perimeter, each tangent/centerline span, and a matched pair of flat and formed rim points for every punch. The formed volume uses the physical mid-thickness radius. With K different from 0.5, thickness times the developed net area can differ from the ideal formed volume.

## Vented bench enclosure

The 1.50 mm chassis and 1.20 mm lid use 5052-H34 aluminium. Both have four open, relieved corners. Two front panel holes, one rear cable hole and four side vents are pierced before forming. Four 9.0 × 4.5 mm obrounds accommodate the M4 mounting screws on a 50 × 50 mm pattern. The removable lid rests on four flush-mounted blind M3 clinch standoffs. Select the nominal or deep version to suit a dry indoor instrument. The design has no sealing, thermal-dissipation, electrical or load certification.

| Shop dimension | D100 | D125 |
| --- | ---: | ---: |
| Chassis tangent web, X × Y | 150 × 100 | 150 × 125 |
| Chassis outside envelope, X × Y × Z | 159 × 109 × 23 | 159 × 134 × 23 |
| Lid tangent web, X × Y | 156.6 × 106.6 | 156.6 × 131.6 |
| Lid outside envelope, X × Y × Z | 163 × 113 × 9.2 | 163 × 138 × 9.2 |
| Chassis blank envelope | 198.404 × 148.404 | 198.404 × 173.404 |
| Lid blank envelope | 176.391 × 126.391 | 176.391 × 151.391 |
| Chassis / lid net cut area, mm² | 26,030.678 / 21,540.198 | 30,990.777 / 25,949.976 |
| Nominal assembly mass including mounting screws, kg | 0.196 | 0.230 |

The Y-minimum tangent and the instrument mounting hardware stay fixed through the change order. The rear panel moves 25 mm and the side flanges lengthen by the same amount. The nominal lid-to-chassis side clearance is 0.80 mm. The raised chassis's 18.50 mm tangent legs bend UP with inside R3.00 and K0.42. The lid's 6.00 mm tangent skirts bend DOWN with inside R2.00 and K0.40. The individual allowances are 5.701991 and 3.895575 mm, respectively.

For example, the left front-panel Ø6.50 hole is centred at X47.50 and flange v=8.00. Its positive-u rim on the marked surface of the formed chassis is (50.75, −3.00, 12.50). The same rim in the flat is at (50.75, −13.701991). The independent proof measures the actual exported STEP edge and looks up the circle in the DXF at both depths.

The selected BSO-M3-25ZI post specifies a 4.22 +0.08/−0.00 mm sheet hole, 4.20 mm maximum shank diameter, 25 mm nominal length, 9.50 mm minimum thread depth and a 6 mm minimum hole-center-to-edge distance. Check the sheet hardness and use the manufacturer's press/anvil installation method. The nominal installed barrel is represented through the sheet. Clinched sheet flow, head serrations and threads use envelope geometry. Install the posts in clear press access, seat the lid on post ends and check fit after finishing. [PEM dimensional and installation data](https://catalog.pemnet.com/item/blind-threaded-standoffs-types-bso-bsoa-bsos/lind-threaded-standoffs-types-bso-bsoa-bsos-metric/bso-m3-25zi)

Install the M4 × 12 mounting screws from inside into the user's tapped support before closing the enclosure. Their nominal projection below the chassis is 10.50 mm. Four M3 × 6 socket caps seat through the lid with 4.80 mm nominal engagement. Verify backing thread depth and seating against the actual fixture. The procurement sheet and BOM give quantities and supplier numbers. [M3 lid screw](https://www.accu.co.uk/metric-cap-head-screws/3817-SSCF-M3-6-A2) · [M4 mounting screw](https://www.accu.co.uk/metric-cap-head-screws/3839-SSCF-M4-12-A2)

## Reproduce the two configurations

Use a new output directory. Run these commands from the source repository with `cadex` on PATH.

```powershell
New-Item -ItemType Directory enclosure-proof
Copy-Item examples/instrument-enclosure.json enclosure-proof/deep.json
cadex validate examples/instrument-enclosure.json
cadex apply enclosure-proof/deep.json examples/deepen-enclosure.json
cadex package examples/instrument-enclosure.json enclosure-proof/D100
cadex package enclosure-proof/deep.json enclosure-proof/D125
cadex verify-package enclosure-proof/D100 --manufacturing
cadex verify-package enclosure-proof/D125 --manufacturing
foreach ($size in 'D100','D125') {
  cadex drawing-book "enclosure-proof/$size/design.json" "enclosure-proof/$size-shop.pdf" --sheet installation --sheet parts_order --sheet chassis_print --sheet lid_print
}
& 'C:/Program Files/FreeCAD 1.0/bin/python.exe' scripts/check-enclosure-fabrication.py enclosure-proof/D100 enclosure-proof/D125 --output enclosure-proof/readback
```

The final command runs an independent consumer of the shipped files using Python with FreeCAD's `FreeCAD` and `Part` modules. It reads both assembly STEPs, inspects every bend axis/radius/length on the four exported formed parts, checks all 38 piercing locations against STEP rim edges and actual DXF cut entities, and independently calculates cut area, perimeter, allowance and formed volume. It writes four full-scale SVG plots from the parsed DXFs and a JSON measurement report. The CAD operations, unfolding and package verification themselves run in Rust. [Independent proof source](../scripts/check-enclosure-fabrication.py)
