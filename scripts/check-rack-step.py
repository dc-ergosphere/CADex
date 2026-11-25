"""Check the issued rack geometry, working backlash, drive motion and contact pairs in FreeCAD."""

import itertools
import json
import math
from pathlib import Path
import sys

import FreeCAD as App
import Part


def close(a, b, tol=3e-6):
    assert abs(a - b) <= tol, (a, b, tol)


def identify(s):
    b = s.BoundBox
    if abs(b.XLength - 130) < 1e-4:
        return "base"
    if abs(b.ZLength - 22.4) < 1e-4:
        return "post"
    if abs(b.ZLength - 11.5) < 1e-4:
        return "pinion"
    if abs(b.ZLength - 11) < 1e-4:
        return "rack"
    if abs(b.ZLength - 16) < 1e-4:
        return "fence"
    if abs(b.XLength - 4) < 1e-4:
        return "stop"
    assert 188 < s.Volume < 189
    return "left screw" if s.CenterOfMass.x < 62 else "right screw"


def rack_form(body, m, x0):
    pitch = math.pi * m
    tan = math.tan(math.radians(20))
    half = (pitch - 0.16) / 4
    root_y = -1.25 * m
    fillet = 0.24 * m
    dx = fillet * math.tan(math.radians(35))
    lefts = []
    rights = []
    roots = []
    tips = []
    angles = []
    for face in body.Faces:
        surf = face.Surface
        if type(surf).__name__ == "Plane":
            n = surf.Axis
            c = face.CenterOfMass
            if abs(n.x) > 0.1 and abs(n.y) > 0.1 and abs(n.z) < 1e-7:
                angles.append(math.degrees(math.atan(abs(n.y / n.x))))
                at_pitch = c.x + c.y * n.y / n.x
                # Traverse a flank toward +Y; a positive X slope belongs to a left flank.
                (lefts if -n.y / n.x > 0 else rights).append(at_pitch - x0)
            if abs(abs(n.y) - 1) < 1e-7 and abs(c.y - m) < 1e-6:
                tips.append(face.BoundBox.XLength)
        elif type(surf).__name__ == "Cylinder" and abs(surf.Radius - fillet) < 1e-6:
            close(surf.Center.y, root_y + fillet)
            roots.append(surf.Center.x - x0)
    assert len(lefts) == len(rights) == len(tips) == 18 and len(roots) == 36
    residuals = []
    expect_roots = []
    lefts.sort()
    rights.sort()
    for i, (left, right) in enumerate(zip(lefts, rights)):
        mid = (i + 0.5) * pitch
        residuals.extend([abs(left - (mid - half)), abs(right - (mid + half))])
        close(right - left, 2 * half)
        if i:
            close(left - lefts[i - 1], pitch)
        expect_roots.extend(
            [mid - half + root_y * tan - dx, mid + half - root_y * tan + dx]
        )
    for got, want in zip(sorted(roots), expect_roots):
        residuals.append(abs(got - want))
    for a in angles:
        close(a, 20, 1e-7)
    for t in tips:
        close(t, 2 * (half - m * tan))
    close(max(residuals), 0)
    return max(residuals)


def complete_ring(body, xyz, radius):
    for edge in body.Edges:
        c = edge.Curve
        if (
            type(c).__name__ == "Circle"
            and abs(c.Radius - radius) < 1e-7
            and abs(c.Axis.z) > 0.99
            and abs(edge.Length - 2 * math.pi * radius) < 1e-5
        ):
            dist = (c.Center - App.Vector(*xyz)).Length
            if dist < 3e-6:
                return dist
    raise AssertionError(("missing circle", xyz, radius))


def gear_form(pinion, cx, cy, m, angle):
    r = 10 * m
    half_angle = (math.pi * m / 2 - 0.08) / (2 * r)
    flanks = [
        f for f in pinion.Faces if type(f.Surface).__name__ == "SurfaceOfExtrusion"
    ]
    assert len(flanks) == 40
    residual = []
    base = []
    for i in range(20):
        for sign in [-1, 1]:
            theta = angle + i * 2 * math.pi / 20 + sign * half_angle
            point = App.Vector(cx + r * math.cos(theta), cy + r * math.sin(theta), 11.2)
            # The three nearest flank centroids include both sides of this tooth.
            near = sorted(flanks, key=lambda f: (f.CenterOfMass - point).Length)[:3]

            def project(face):
                distance, points, _ = Part.Vertex(point).distToShape(face)
                return distance, points[0][1], face

            d, p, f = min((project(f) for f in near), key=lambda z: z[0])
            u, v = f.Surface.parameter(p)
            n = f.normalAt(u, v)
            rb = abs((p.x - cx) * n.y - (p.y - cy) * n.x) / math.hypot(n.x, n.y)
            residual.append(d)
            base.append(abs(rb - r * math.cos(math.radians(20))))
    close(max(residual), 0, 2e-4 * m)
    close(max(base), 0, 0.002)
    return max(residual), max(base)


def inspect(case):
    s = Part.read(case["path"])
    assert len(s.Solids) == 8
    bodies = {identify(b): b for b in s.Solids}
    assert len(bodies) == 8
    for b in bodies.values():
        assert b.isValid() and b.Volume > 0
        b.check(True)
    m, tr = case["module"], case["travel"]
    rack, pinion = bodies["rack"], bodies["pinion"]
    r = 10 * m
    p = math.pi * m
    cx = 12 + 12 * p
    cy = r
    left = 12 + tr
    rack_err = rack_form(rack, m, left)
    theta = -math.pi / 2 + tr / r
    gear_err, base_err = gear_form(pinion, cx, cy, m, theta)
    complete_ring(
        pinion,
        (
            cx + 8 * math.cos(theta) - 8 * math.sin(theta),
            cy + 8 * math.sin(theta) + 8 * math.cos(theta),
            19.7,
        ),
        0.8,
    )
    for x, y in itertools.product([0, 118], [-44, 27]):
        complete_ring(bodies["base"], (x, y, 8), 2.75)
    close(bodies["fence"].BoundBox.XMin, left + 5)
    close(rack.BoundBox.XMin, left)
    close(rack.BoundBox.XLength, 18 * p)
    gap = rack.distToShape(pinion)[0]
    expected = 0.16 / 2 * math.cos(math.radians(20))
    close(gap, expected, 2e-5)
    close(pinion.distToShape(bodies["post"])[0], 0.05)
    close(rack.distToShape(bodies["base"])[0], 0.15)
    close(rack.distToShape(bodies["stop"])[0], 0.1)
    expected_overlaps = {
        frozenset(["base", "post"]): math.pi * (2.5**2 - 2.1**2) * 7,
        frozenset(["rack", "left screw"]): math.pi * (2**2 - 1.65**2) * 4.1,
        frozenset(["rack", "right screw"]): math.pi * (2**2 - 1.65**2) * 4.1,
    }
    other = 0.0
    expected_found = {}
    for (name_a, a), (name_b, b) in itertools.combinations(bodies.items(), 2):
        measured = a.common(b).Volume if a.BoundBox.intersect(b.BoundBox) else 0.0
        pair = frozenset([name_a, name_b])
        if pair in expected_overlaps:
            close(measured, expected_overlaps[pair], 1e-4)
            expected_found[" / ".join(sorted(pair))] = measured
        else:
            other = max(other, abs(measured))
            close(measured, 0, 1e-6)
    return dict(
        name=case["name"],
        module_mm=m,
        travel_mm=tr,
        rotation_degrees=math.degrees(theta),
        measured_gap_mm=gap,
        expected_gap_mm=expected,
        maximum_rack_flank_or_root_error_mm=rack_err,
        maximum_pinion_flank_position_error_mm=gear_err,
        maximum_recovered_base_radius_error_mm=base_err,
        solids=8,
        pairs=28,
        nominal_thread_intersections_mm3=expected_found,
        other_intersection_max_mm3=other,
    )


def main(out):
    data = {
        "freecad": ".".join(App.Version()[:3]),
        "occt": Part.OCC_VERSION,
        "poses": [inspect(c) for c in json.loads((out / "cases.json").read_bytes())],
    }
    (out / "independent-step.json").write_text(
        json.dumps(data, indent=2), encoding="utf-8"
    )
    print(json.dumps(data, indent=2))


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
