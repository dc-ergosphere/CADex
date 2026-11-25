"""Independently inspect installed solids with FreeCAD's OCCT STEP reader."""

import itertools
import json
import math
from pathlib import Path
import sys

import FreeCAD
import Part

TOL = 3e-6


def near(measured, wanted, tol=TOL):
    assert abs(measured - wanted) <= tol, (measured, wanted, tol)


def box(s):
    b = s.BoundBox
    return (b.XMin, b.YMin, b.ZMin, b.XMax, b.YMax, b.ZMax)


def vector(v):
    return (v.x, v.y, v.z)


def ring_residual(s, center, radius, axis):
    candidates = []
    for edge in s.Edges:
        c = edge.Curve
        if type(c).__name__ != "Circle":
            continue
        if abs(abs(c.Axis.dot(FreeCAD.Vector(*axis))) - 1) > 1e-8:
            continue
        gap = max(math.dist(vector(c.Center), center), abs(c.Radius - radius))
        if gap <= TOL:
            candidates.append((edge.Length, gap))
    assert candidates, (center, radius)
    near(sum(length for length, _ in candidates), 2 * math.pi * radius)
    return max(gap for _, gap in candidates)


def face_station(s, station):
    """Find an actual trimmed face normal to X spanning a requested X station."""
    planes = [
        f.CenterOfMass.x
        for f in s.Faces
        if type(f.Surface).__name__ == "Plane" and abs(abs(f.Surface.Axis.x) - 1) < 1e-8
    ]
    value = min(planes, key=lambda v: abs(v - station))
    near(value, station)
    return value


def role(s):
    b = s.BoundBox
    x = round(b.XLength, 3)
    y = s.CenterOfMass.y
    if x == 125:
        return "base"
    if x == 18:
        return "jaw"
    if x == 94.2:
        return "spindle"
    if x == 21:
        return "wheel"
    if x == 91:
        return "rod" + ("-" if y < 0 else "+")
    if x == 4:
        return "fixed_face" if s.CenterOfMass.x < 32 else "moving_face"
    if 188 < s.Volume < 189:
        if b.ZLength > 10:
            return "bridge_screw" + ("-" if y < 0 else "+")
        return ("fixed_screw" if s.CenterOfMass.x < 32 else "moving_screw") + (
            "-" if y < 0 else "+"
        )
    if x == 12 and b.YLength > 30:
        return "bridge"
    if s.Volume < 24:
        return (
            "wheel_pin"
            if s.CenterOfMass.x > 110
            else ("guide_pin" + ("-" if y < 0 else "+"))
        )
    raise ValueError((s.Volume, box(s)))


def inspect(case):
    source = Part.read(case["path"])
    assert len(source.Solids) == 18
    for s in source.Solids:
        assert s.isValid() and s.Volume > 0
        s.check(True)
    solids = {role(s): s for s in source.Solids}
    assert len(solids) == 18
    opening = case["opening"]
    jaw_x = 35 + opening
    spindle, jaw, base = solids["spindle"], solids["jaw"], solids["base"]
    wheel, bridge = solids["wheel"], solids["bridge"]
    gap = solids["fixed_face"].distToShape(solids["moving_face"])[0]
    near(gap, opening)
    for key in ["fixed_face", "moving_face"]:
        _, y0, z0, _, y1, z1 = box(solids[key])
        near(y1 - y0, case["width"])
        near(z1 - z0, case["height"])
    rings = []
    for x, y, z in itertools.product([5, 120], [-20, 20], [0, 8]):
        rings.append(ring_residual(base, (x, y, z), 2.75, (0, 0, 1)))
    for x in [jaw_x, jaw_x + 18]:
        for y in [-13, 13]:
            rings.append(ring_residual(jaw, (x, y, 15), 3.06, (1, 0, 0)))
        rings.append(ring_residual(jaw, (x, 0, 17), 3.4, (1, 0, 0)))
    for x, r in [(32, 3.5), (32.5, 4), (95.7, 4), (97.9, 7), (126.2, 4)]:
        rings.append(ring_residual(spindle, (x, 0, 17), r, (1, 0, 0)))
    phase_deg = -360 * (opening - 6) / 1.25
    for i in range(3):
        a = math.radians(phase_deg + i * 120)
        for x in [126.2, 131.2]:
            rings.append(
                ring_residual(
                    wheel, (x, 10 * math.cos(a), 17 + 10 * math.sin(a)), 2.5, (1, 0, 0)
                )
            )
    for x in [98, 110]:
        rings.append(ring_residual(bridge, (x, 0, 17), 4.06, (1, 0, 0)))
    inner = face_station(bridge, 98) - face_station(spindle, 97.9)
    outer = face_station(wheel, 110.2) - face_station(bridge, 110)
    near(inner, 0.1)
    near(outer, 0.2)
    collar_to_tip = face_station(spindle, 126.2) - face_station(spindle, 97.9)
    bore_depth = face_station(wheel, 126.2) - face_station(wheel, 110.2)
    bridge_width = face_station(bridge, 110) - face_station(bridge, 98)
    corners = [
        collar_to_tip
        + i * 0.025
        - (bore_depth + j * 0.025)
        - (bridge_width + k * 0.025)
        for i, j, k in itertools.product([-1, 1], repeat=3)
    ]
    near(min(corners), 0.225)
    near(max(corners), 0.375)
    tip = face_station(spindle, 32)
    entry = face_station(jaw, jaw_x + 18)
    ext = (tip + 0.5, tip + 0.5 + 61)
    internal = (entry - 0.75 - 16.5, entry - 0.75)
    full = max(0, min(ext[1], internal[1]) - max(ext[0], internal[0]))
    near(full, 16.5)
    near(jaw.distToShape(bridge)[0], 45 - opening)
    expected = {frozenset(["jaw", "spindle"]): math.pi * (4**2 - 3.4**2) * 18}
    for sign in ["-", "+"]:
        for host, hardware, engagement in [
            ("base", "fixed_screw", 8.1),
            ("jaw", "moving_screw", 8.1),
            ("bridge", "bridge_screw", 9.1),
        ]:
            expected[frozenset([host, hardware + sign])] = (
                math.pi * (2**2 - 1.65**2) * engagement
            )
    shared = {}
    max_other = 0
    for (ka, a), (kb, b) in itertools.combinations(solids.items(), 2):
        ba, bb = box(a), box(b)
        if any(ba[i] > bb[i + 3] + TOL or bb[i] > ba[i + 3] + TOL for i in range(3)):
            continue
        volume = a.common(b).Volume
        pair = frozenset([ka, kb])
        if pair in expected:
            near(volume, expected[pair], 2e-4)
            shared[" / ".join(sorted(pair))] = volume
        else:
            near(volume, 0, 1e-5)
            max_other = max(max_other, abs(volume))
    assert len(shared) == 7
    return dict(
        name=case["name"],
        solids=18,
        tested_pairs=153,
        opening_mm=gap,
        insert_width_mm=case["width"],
        insert_height_mm=case["height"],
        analytic_rings=len(rings),
        maximum_ring_error_mm=max(rings),
        spindle_phase_degrees=phase_deg,
        full_thread_overlap_from_declared_stations_mm=full,
        installed_collar_gap_mm=inner,
        installed_hub_gap_mm=outer,
        worst_case_endplay_mm=[min(corners), max(corners)],
        pullback_to_bridge_mm=45 - opening,
        intended_smooth_thread_overlaps_mm3=shared,
        max_other_overlap_mm3=max_other,
    )


def main(out):
    result = [inspect(case) for case in json.loads((out / "cases.json").read_bytes())]
    data = {
        "freecad_version": ".".join(FreeCAD.Version()[:3]),
        "occt_version": Part.OCC_VERSION,
        "installations": result,
    }
    (out / "independent-step.json").write_text(
        json.dumps(data, indent=2), encoding="utf-8"
    )
    print(json.dumps(data, indent=2))


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
