# Constrained lines and circular arcs

A named sketch can supply the outside and inside boundaries of one extrusion from a single solution. Coordinates are millimetres in the sketch plane. Each named point contributes two variables and its initial coordinates select the solver's starting branch. The existing fix, dimension, midpoint, alignment and angle constraints continue to apply.

Use `points` and `constraints` as before. Add `curves` for directed geometry, and `loops` for ordered closed profiles. A line names two endpoints. A circular arc names its endpoints, centre, positive radius and direction. From the positive normal of the sketch plane, `ccw` is counterclockwise. Either direction can describe the longer arc. A full circle can use two arcs with distinct endpoints.

```json
{
  "points": {"c":[0,0],"a":[10,0],"b":[0,10],"p":[10,-5]},
  "curves": {
    "land":{"kind":"line","from":"p","to":"a"},
    "round":{"kind":"arc","center":"c","from":"a","to":"b","radius":10,"sweep":"ccw"},
    "return":{"kind":"line","from":"b","to":"p"}
  },
  "loops": {"perimeter":["land","round","return"]},
  "constraints": [
    {"kind":"fix","point":"c","at":[0,0]},
    {"kind":"fix","point":"a","at":[10,0]},
    {"kind":"fix","point":"b","at":[0,10]},
    {"kind":"fix","point":"p","at":[10,-5]},
    {"id":"nose_join","kind":"tangent","line":"land","arc":"round","at":"a","sense":"aligned"}
  ]
}
```

A radius may be a parameter expression such as `"rim_radius+allowance"`. The centre is an ordinary named point. Each arc contributes two solver equations that drive the distance of each endpoint from the centre to its prescribed radius. Tangency solves for the line and arc contact on that circle. Its `at` point must be a named endpoint of both curves. Separate points occupying the same coordinates cannot establish this topological join.

`aligned` requires the authored line direction to agree with the forward traversal tangent of the arc. `opposed` requires the opposite direction. This applies at either end of the arc. For a counterclockwise arc with outward radius vector (u, v), the forward unit tangent is (−v, u) after normalization. Clockwise reverses it. The angular branch is enforced by the two components of the difference between the unit line direction and required tangent. Their local Jacobian has rank one at a satisfied join.

A curve-loop list names each directed edge once, ending on the first edge's named start. Adjacent endpoints must share the same name. Winding can be clockwise or counterclockwise. For a shared outer and hole sketch, use the following profile on the extrusion.

```json
{
  "op":"extrude",
  "id":"blank",
  "profile":{
    "sketch":{"points":{},"curves":{},"loops":{},"constraints":[]},
    "loop":"outline",
    "holes":["slot"]
  },
  "length":6
}
```

Replace the empty sketch with the design declarations. The [editable linkage plate](../examples/curved-linkage.json) includes a complete outer loop and slot with eight tangent joins. An unshared named loop can also be used anywhere a sketch contour is accepted. Older ordered point lists such as `"loop":["a","b","c","d"]` still construct polygons. The generated B-rep uses analytic circular arcs with a point halfway along the selected sweep. The kernel validates the trimmed planar face and its holes before extrusion.

## Inspect the solution

`cadex solve-sketch FILE` accepts the sketch itself or a document with `sketch` and `parameters`. The result reports solved points, named curve endpoints, arc centres, radius, signed sweep in degrees, arc midpoint, geometric length, loop membership and tangent-direction witnesses. For each tangent, `mismatch_deg` is the signed angle from the line direction to the required tangent. A satisfied join reads zero. Unsolved systems retain their per-rule residuals for diagnosis.

`equations` counts scalar residual components. `rank` is the numerical rank of the local residual Jacobian, and `dof` is two times the number of named points minus that rank. Redundant dimensions are allowed when consistent. Their extra residual rows do not remove further degrees of freedom. The solver retains its existing damped local least-squares iteration, a maximum component residual of 1e−8, and an SVD rank cutoff of 1e−8 times the largest singular value. Point and radius residuals are in mm, tangent direction residuals are dimensionless. These are local numerical diagnostics.

An underconstrained solution reports the remaining local degrees of freedom. An incompatible set reports `unsatisfied` and per-rule residuals, including implicit `arc:NAME` radius equations. Production profiles require a fully constrained solution by default. An explicitly authored `allow_underconstrained:true` accepts a consistent underconstrained sketch. Conflicting constraints still fail materialization.

Select noncollapsed starting guesses near the required assembly of tangent branches. Directed arcs require resolvable endpoints and enough sagitta to distinguish their circular path from its chord. The linear threshold is at least 1e−7 mm, increased by 32 floating-point epsilons times the largest absolute coordinate near the curve. This is a local planar line/arc solver. It supports line-to-circle tangency at a shared endpoint. Circle-to-circle tangency, general conic and spline constraints, and a search of all nonlinear solution branches lie outside its scope.

[Independent linkage qualification](curved-linkage-qualification.md)
