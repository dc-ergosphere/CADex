# Smoothly bent round tube

Start a part with `bent_tube` to form a constant-wall round tube from a sequence of tangent lines and circular bends. Dimensions use millimetres in the part's right-handed definition frame. The two end stations are centres of square-cut end faces. Each intermediate station is the theoretical intersection of two consecutive straight centre lines. Put one **centreline radius** in `bend_radii` for each intermediate station, in the same order. All dimensions and coordinates accept part or project parameter expressions.

```json
{
  "id": "stock",
  "op": "bent_tube",
  "outer_diameter": 8,
  "wall": 1,
  "stations": [[0,0,0],[50,0,0],[50,75,0],[50,75,70]],
  "bend_radii": [12,18]
}
```

A two-station route with an empty radii array makes straight round stock. Use 2 through 64 stations. Each bend must turn through a strictly positive angle below 180 degrees. The implementation rejects directions within 0.000001 radian of collinearity or reversal, and arcs whose midpoint departs from the chord by 0.0000001 mm or less. Omit redundant collinear intermediate stations. The wall, bore radius, remaining straight runs and the difference between centreline and outer tube radii must each exceed 0.00001 mm. The same separation threshold applies between the exterior envelopes of nonadjacent spans. A positive tangent length at both ends is required. A feature error identifies the conflicting stations or spans. The guarded edit workflow keeps the saved revision intact on failure.

## Reading the bend schedule

```powershell
cadex bend-schedule water-loop.json water_loop --csv shop-bends.csv
cadex cut-list water-loop.json water_loop
cadex package water-loop.json shop
cadex verify-package shop --manufacturing
```

`bend-schedule` accepts a part or assembly name. Each part row carries its drawing mark, source feature, material, order quantity, OD, wall and developed length. Operations alternate between a straight and a bend. Cumulative start and end distances measure **along the developed centreline from the first end**. A straight length spans the two tangent points, or the end face and its first tangent point. Bend arc length equals centreline radius times turn angle in radians. `stock_length_mm` is the sum for one tube and `total_stock_mm` includes the ordered quantity.

For each bend, the signed normal is the normalized cross product of the incoming and outgoing **forward** feed tangents. Positive bend angle follows the right-hand rule about that normal. Roll rotates the previous oriented normal onto the current normal about the incoming forward tangent. A positive roll follows the right-hand rule about that tangent. Viewed **toward the operator from the far end**, with forward feed pointing at the observer, positive roll appears counterclockwise. The first roll is zero and its actual normal gives the fixture reference. Successive coplanar bends in the same direction have zero roll. A coplanar reverse bend is recorded as +180 degrees. The two physical rotation paths for a 180-degree turn give the same final orientation.

Part operations specify local tangent endpoints, bend centres, signed plane normals and tangent directions. Assembly reports add occurrence paths, row-major part-to-world transforms and installed bend normals and feed directions. Rigid placement rotates the normals and tangents, and translates the points. The signed interplane rotation and developed lengths are invariant.

Package files `bends/PART.json` and `bends/PART.csv` describe one nominal blank per fabricated part definition. Assembly `cuts/ASSEMBLY.csv` rows identify each tube, its drawing mark, installed quantity, OD, wall and total required developed stock. The verifier regenerates the bend schedule from the editable source. It checks individual operation order, lengths, rotations and the aggregate ordering rows. The stock schedule describes the original blank when later machining features are present.

## Forming limits

The model uses circular, constant-wall sections, open ends and ideal tangent circular arcs. It supports square-cut stock formed without branches. Add separately defined end fittings or manifolds as assembly occurrences. The developed geometry supplies a nominal bending setup. Clamp length, die clearance, machine-axis signs, cut reserve, neutral-axis shift, springback, ovality and thinning depend on the actual material and tooling. Establish those values with the selected process. A hydraulic rating requires separate qualification.

## Water circulation fixture

`examples/water-loop.json` contains a complete two-port bench fixture. Water enters one hose tail, passes through its low manifold port and formed supply tube, crosses the drilled raised header and returns through the second formed tube and hose tail. Both bending setups feed from the low manifold toward the raised header. Water flows in the reverse direction through the return tube. The near manifold and raised header bolt to the base. The soldered cross-drill closure and the two turned hose tails have individual part drawings. All wetted pieces are defined in the model. The circulating water supply, hoses, hose clamps and fasteners to the customer's bench are external service interfaces.

The baseline stand pitch is 240 mm. Changing project parameter `stand_pitch` to 300 mm extends exactly one straight by 60 mm on each tube. The bend stations and assembly drawings follow that pitch. The supply tube has five right-angle bends and a 40π mm total arc length. The return's sloping entrance turns by 53.130102 degrees into the vertical. Its other four bends turn 90 degrees. Each route includes out-of-plane rolls and a coplanar reverse bend.
