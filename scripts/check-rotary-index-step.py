"""Independent continuous rotary fixture audit. Read every emitted pose in FreeCAD."""

import json
import math
import hashlib
from pathlib import Path
import sys
import FreeCAD as App
import Part

out = Path(sys.argv[1])
V = App.Vector
left = App.Placement(V(31, -24, 42), App.Rotation(V(1, -2, 3), 31))
twin = App.Placement(V(220, 45, 10), App.Rotation(V(0, 0, 1), -35))


def read(p):
    return json.loads(p.read_bytes())


def close(a, b, tol=2e-5):
    assert abs(a - b) < tol, (a, b, tol)


def vclose(a, b, tol=2e-5):
    close((a - b).Length, 0, tol)


def line_distance(pt, surface):
    return (pt - surface.Center).cross(surface.Axis).Length


def cylinders(shape, d):
    return [
        f.Surface
        for f in shape.Faces
        if isinstance(f.Surface, Part.Cylinder) and abs(2 * f.Surface.Radius - d) < 2e-5
    ]


def body(bodies, d, pt, axis):
    matches = [
        s
        for s in bodies
        if any(
            line_distance(pt, c) < 2e-5 and abs(abs(c.Axis.dot(axis)) - 1) < 2e-6
            for c in cylinders(s, d)
        )
    ]
    assert len(matches) == 1, (d, pt, len(matches))
    return matches[0]


def surface_distance(point, shape):
    vertex = Part.Vertex(V(*point))
    return min(vertex.distToShape(f)[0] for f in shape.Faces)


root = out / "poses"
poseindex = read(root / "index.json")
geometries = {}
variables = {}
# Travel 42 plus carriage X8. Track start Z4 plus pivot height 16.
pivot = V(50, 15, 20)
axis = left.Rotation.multVec(V(0, 0, 1))
normal_twin = twin.Rotation.multVec(V(0, 0, 1))


def gripxy(angle):
    return pivot + V(
        27 * math.cos(math.radians(angle)), 27 * math.sin(math.radians(angle)), 0
    )


coarse = {}
for info in poseindex:
    angle = info["angle_deg"]
    path = root / info["step"]
    assert hashlib.sha256(path.read_bytes()).hexdigest() == info["sha256"]
    assembly = Part.read(str(path))
    assert len(assembly.Solids) == 16 and assembly.isValid()
    solids = assembly.Solids
    blade = body(solids, 6.06, left.multVec(pivot), axis)
    other = body(solids, 6.06, twin.multVec(pivot), normal_twin)
    post = body(solids, 8, left.multVec(V(50, 39, 4)), axis)
    handle = body(solids, 8, left.multVec(gripxy(angle)), axis)
    # Read the second bore of each blade. These establish the actual outer
    # installation, the physical hand of the rotation and the stationary twin.
    left_tap = cylinders(blade, 3)
    right_tap = cylinders(other, 3)
    assert len(left_tap) == len(right_tap) == 1
    close(line_distance(left.multVec(gripxy(angle)), left_tap[0]), 0)
    close(line_distance(twin.multVec(gripxy(7.5)), right_tap[0]), 0)
    pair = {}
    for label, s, t in [("blade_post", blade, post), ("grip_twin", handle, other)]:
        overlap = s.common(t).Volume
        gap = s.distToShape(t)[0] if overlap <= 1e-8 else 0.0
        pair[label] = {
            "distance_mm": gap,
            "overlap_mm3": overlap,
            "first": s,
            "second": t,
        }
    geometries[angle] = pair
    # Expected axial ranges overlap by 3 mm. In the blade's transverse
    # plane, project the stop centre into the rectangular blank's XY frame.
    a = math.radians(angle)
    xp = 24 * math.sin(a)
    yp = 24 * math.cos(a)
    fx = max(-5, min(32, xp))
    fy = max(-4, min(4, yp))
    estimate = max(0, math.hypot(xp - fx, yp - fy) - 4)
    close(pair["blade_post"]["distance_mm"], estimate)
    if angle in [-50, 5, 60, 115, 170]:
        assert estimate > 1
        coarse[angle] = estimate
    variables[angle] = {
        "analytic_gap_mm": estimate,
        "step_gap_mm": pair["blade_post"]["distance_mm"],
        "step_overlap_mm3": pair["blade_post"]["overlap_mm3"],
        "repeat_angle_deg": 7.5,
        "installed_solids": 16,
    }
records = []
for label in ["certified", "collision", "budget", "repeated"]:
    data = read(out / (label + ".json"))["result"]
    vclose(V(*data["pivot_world_mm"]), left.multVec(pivot))
    vclose(V(*data["axis_world"]), axis)
    radius = data["radius_bound_mm"]
    margin = data["measurement_margin_mm"]
    exact_radius = 31 if label == "repeated" else math.hypot(32, 4)
    assert radius >= exact_radius
    box = data["moving_bounds_world_mm"]
    measured_axis = V(*data["axis_world"])
    measured_pivot = V(*data["pivot_world_mm"])
    corner = max(
        (V(x, y, z) - measured_pivot).cross(measured_axis).Length
        for x in [box[0][0], box[1][0]]
        for y in [box[0][1], box[1][1]]
        for z in [box[0][2], box[1][2]]
    )
    close(radius, corner + data["radius_margin_mm"], 1e-9)
    distances = {}
    worst_witness = 0.0
    for sample in data["samples"]:
        angle = sample["angle_deg"]
        a = geometries[angle]["grip_twin" if label == "repeated" else "blade_post"]
        close(a["distance_mm"], sample["distance_mm"])
        close(a["overlap_mm3"], sample["intersection_volume_mm3"])
        distances[angle] = a["distance_mm"]
        first = sample["witness_first_mm"]
        second = sample["witness_second_mm"]
        # The colliding blade and post have intersecting boundaries. In
        # this fixture their zero-gap witness lies on both trimmed faces.
        res = max(
            surface_distance(first, a["first"]),
            surface_distance(second, a["second"]),
        )
        worst_witness = max(worst_witness, res)
        close(res, 0)
        close((V(*first) - V(*second)).Length, sample["distance_mm"])
        if sample["intersection_volume_mm3"] > 1e-8:
            assert a["overlap_mm3"] > 0
    last = data["range_deg"][0]
    lower = []
    for cell in data["intervals"]:
        lo, hi = cell["range_deg"]
        close(lo, last)
        last = hi
        span = math.radians(hi - lo)
        nearest = min(distances[lo], distances[hi]) - 2 * radius * math.sin(
            0.5 * min(math.pi, span / 2)
        )
        average = (distances[lo] + distances[hi] - radius * span) / 2
        bound = max(0, max(nearest, average) - margin)
        close(bound, cell["lower_bound_mm"])
        lower.append(bound)
    close(last, data["range_deg"][1])
    close(min(lower), data["lower_bound_mm"])
    if data["status"] == "certified":
        assert min(lower) >= data["minimum_mm"]
    if label == "collision":
        assert data["closest_observed"]["intersection_volume_mm3"] > 0
    records.append(
        {
            "case": label,
            "status": data["status"],
            "evaluations": len(distances),
            "smallest_independent_lower_bound_mm": min(lower),
            "closest_angle_deg": data["closest_observed"]["angle_deg"],
            "closest_native_gap_mm": data["closest_observed"]["distance_mm"],
            "worst_surface_witness_error_mm": worst_witness,
            "max_physical_radius_mm": exact_radius,
            "certified_radius_bound_mm": radius,
        }
    )
assert len(coarse) == 5
(out / "independent-step.json").write_text(
    json.dumps(
        {"cases": records, "poses": variables, "clear_five_pose_grid": coarse}, indent=2
    )
    + "\n"
)
