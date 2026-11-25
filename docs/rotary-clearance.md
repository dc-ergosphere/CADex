# Continuous clearance about one revolute mate

Use `rotary_clearance_mm` to bound the nominal gap between an installed moving part and a fixed part for an entire angular sector. The check uses their native solids and the physical revolute mate in the assembly. This example follows the registered arm through a tilted, repeated fixture.

```json
{
  "id": "operating_sector",
  "ref": "index_fixture",
  "metric": "rotary_clearance_mm",
  "first": "left/arm/blade",
  "second": "left/post",
  "rotation": {
    "revolute": "left/arm",
    "from_deg": -50,
    "to_deg": 45
  },
  "minimum_mm": 1,
  "max_evaluations": 65
}
```

The two leaves and the revolute occurrence are paths relative to `ref`. The mate can carry an assembly, its descendants and siblings attached by mates. Exactly one checked leaf must be carried by that joint. All other coordinates keep their current installed values. This includes the same joint in another occurrence of a repeated assembly. The reported `moving_occurrence` is selected by the attachment graph and can be either input. Witness points keep the original `first` and `second` order.

Angles are unwrapped degrees, strictly increasing from `from_deg` to `to_deg`. The whole requested range must fit any authored joint limits. Positive follows the right-hand rule about the placed source datum's Z axis. A sector crossing a turn can use 350 through 375 degrees. Multi-turn sectors are supported. Equal endpoint poses still require a bound covering the intervening rotation.

`minimum_mm` must be positive. The default budget is 257 native evaluations and at least two are required for the endpoints. Each sample rigidly rotates the actual moving solid about the installed pivot while all other leaf geometry stays fixed. A sample supplies native minimum distance, ordered witness points in the root coordinate frame and common volume.

## Certificate

Let R be an upper bound on the distance of every point in the moving solid to the joint line. CADex computes an enclosing world box from native geometry, with triangulations disabled. Distance to a line is convex, so the maximum radius on this box occurs at a corner. The reported `radius_bound_mm` is the largest of the eight corner radii plus the stated allowance for topology tolerance, kernel resolution and coordinate rounding. This radius applies throughout the rotation. An off-axis or strongly tilted installation can increase the enclosing-box bound.

For a change in angle θ radians, the maximum point displacement is bounded by `K(θ) = 2R sin(min(|θ|, π)/2)`. Saturating this upper envelope at 2R preserves coverage for angles beyond a half-turn. A second bound uses angular speed R millimetres per radian. Let d₀ and d₁ be the measured endpoint gaps for an interval of width w radians. The interval lower bound before the numerical margin is the larger of

* `min(d₀,d₁) − K(w/2)`, since every pose is within half the interval of one endpoint
* `(d₀ + d₁ − Rw)/2`, from adding the two angular distance inequalities at an arbitrary interior pose

The check subtracts `measurement_margin_mm` and floors the result at zero. The margin includes both native solids' topology tolerances, a 0.000001 mm kernel allowance and floating-point allowances that scale with world coordinates, radius and angle. The evaluator also checks that measured endpoint gaps are consistent with the bounded relative displacement.

The weakest interval is bisected until one of three outcomes is reached.

| Status | Meaning |
|---|---|
| `certified` | Every interval lower bound reaches the requested minimum, including its endpoints. |
| `failed` | A measured gap plus margin is below the minimum, or the computed native common volume is positive. |
| `indeterminate` | An interval remains unresolved when the evaluation budget or angular representation is exhausted. |

`cadex check-report PROJECT CHECK` returns the status, world axis and pivot, current coordinate, moving box, radius and numerical margins. All sampled angles, native witnesses, common volumes and the final interval partition are included. The minimum interval bound is reported separately from the closest measured gap. Validation, guarded apply and manufacturing packages require a certified check.

This models a rigid, independently positioned joint and exact nominal part geometry within the stated numerical allowances. Concurrent sliders, coupled rotational controls, flexible deformation, manufacturing variation and transient loads require separate analysis. Large radii, marginal clearances and very wide ranges can consume more samples.

[Editable index fixture](../examples/rotary-index-fixture.json) · [Independent qualification](rotary-index-qualification.md)
