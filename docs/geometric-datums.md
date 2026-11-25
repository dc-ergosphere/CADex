# Mating to measured geometry

Place a part by a flat mounting face and one cylindrical register. A second register fixes clocking. CADex finds the selected faces again on each build, after all part features and any linked or embedded STEP source have been applied. The resulting named frame works as the source or target of the ordinary assembly mate.

The following definition locates the lower face and two bushing seats of the tooling pallet payload. Coordinates and distances are millimetres in the **part definition**. Rays can start in an opening. Each ray must begin in free space, hit its intended face before any other face and enter material.

```json
{
  "datums": {
    "mount": {
      "kind": "plane_axis",
      "plane": {
        "from": [0, 10, -15], "direction": [0, 0, 1], "max_mm": 60,
        "outward": [0, 0, -1]
      },
      "axis": {
        "from": [-25, 0, 5], "direction": [0.23, 1, 0], "max_mm": 8,
        "sense": "bore", "diameter_range_mm": [11.99, 14.01]
      },
      "clock": { "axis": {
        "from": [25, 0, 5], "direction": [0.23, 1, 0], "max_mm": 8,
        "sense": "bore", "diameter_range_mm": [11.99, 14.01]
      }},
      "z_side": "inward", "max_tilt_deg": 0.1
    }
  }
}
```

* `from` is the ray origin and `direction` is normalized. `max_mm` is a finite search distance. Use a point in the interior of the intended trimmed face. Shared edges, seams, grazing hits, zero-distance starts, wrong surface types and indeterminate first hits produce a build error. A nearer planar face occluding a bore also produces an error. Each numeric selector component accepts an explicit parameter expression such as `{"expr":"table_t-4"}`.
* `plane.outward` is an expected material-outward direction used to guard against face reversals. Z follows the measured outward normal by default. Use `z_side: "inward"` to reverse it, for example to mate a plate underside to an upward-facing table.
* `axis.sense` must be `bore` or `shaft`. The selector checks the measured relationship between the radius vector and the oriented surface normal. Optional inclusive `diameter_range_mm` limits guard against selection of a counterbore or a changed shank.
* The origin is the intersection of the cylinder's supporting line with the mounting plane. The intersection can lie in the opening. Each supporting cylinder axis must lie within `max_tilt_deg` of the plane normal considered as an unoriented line. The same tolerance bounds the outward normal against its expected direction. The report gives the observed normal and axis tilt in degrees, including angles small enough for the direction cosine to round to one. The default is 0.1 degrees and the supported interval is 0 through 89 degrees. When a tilted axis is deliberately accepted, the plane normal still defines Z and the actual axis determines the intersection.
* With a second cylinder, X points from the primary intersection to the second intersection. With `"clock":{"vector":[1,0,0]}`, X follows the vector projected into the plane. Coincident centres and a vector parallel to the normal are errors. Y is the cross product of Z and X. This yields a rigid right-handed frame.
* A `plane_axis` datum belongs to a single part solid. Planes and right circular cylinders must be reported as analytic surfaces by the native kernel. Spline approximations, mesh facets purporting to describe cylinders, and casts through material are outside the selector's scope. A broad diameter range can include several intended engineering sizes. The first valid material hit along the authored ray controls selection. The selector cannot establish the identity of two geometrically indistinguishable replacement surfaces.

Read a definition-space frame and inspect the same frame through a tilted occurrence.

```text
cadex datum-report tooling-pallet.json payload mount
cadex datum-report tooling-pallet.json tilted_fixture mount --occurrence station/plate
cadex tree tooling-pallet.json payload
cadex capture tooling-pallet.json tilted_fixture installed.png
cadex check-report tooling-pallet.json primary_axis_offset_mm
```

The report includes the assembled right-handed basis, ray origins, unit directions, search bounds, travel distances and first-hit points in local and world coordinates. It gives material-outward normals, measured diameters, cylinder axis stations, directions and their intersections with the plane. The reported cylinder direction is oriented toward the outward plane normal to remove STEP surface-parameter sign dependence. Imported solids identify their embedded source SHA-256 and solid index. Numeric `origin`, `x` and `z` datums continue to support ordinary mates and can also be inspected with `datum-report`.

[Editable tooling pallet](../examples/tooling-pallet.json) · [Independent qualification](geometric-datums-qualification.md)
