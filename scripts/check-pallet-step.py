"""Read installed pallet solids and six-page books independently.

Run with FreeCAD's Python and the output of qualify-pallet.py as the argument.
"""

import base64
import hashlib
import json
import math
from pathlib import Path
import sys
import tempfile
import FreeCAD as App
import Part

root = Path(sys.argv[1])
V = App.Vector
pose = App.Placement(V(21, -17, 35), App.Rotation(V(1, 1, 0.5), 23))


def close(a, b, tol=3e-6):
    assert abs(a - b) < tol, (a, b, tol)


def vclose(a, b):
    close((a - b).Length, 0)


def arr(a):
    return [a.x, a.y, a.z]


def obj(p):
    return json.loads(p.read_bytes())


def load(name, folder):
    files = list((folder / "package").rglob(name + ".step"))
    assert len(files) == 1, files
    shape = Part.read(str(files[0]))
    assert shape.isValid()
    return shape


def zcyl(body):
    cs = []
    for face in body.Faces:
        s = face.Surface
        if isinstance(s, Part.Cylinder) and abs(abs(s.Axis.z) - 1) < 1e-7:
            cs.append((face, s))
    return cs


def cylinder(body, x, y, d, zmin, zmax):
    matches = []
    for face, s in zcyl(body):
        if (
            math.hypot(s.Center.x - x, s.Center.y - y) > 3e-6
            or abs(2 * s.Radius - d) > 3e-6
        ):
            continue
        ends = [v.Point.z for v in face.Vertexes]
        if abs(min(ends) - zmin) < 3e-6 and abs(max(ends) - zmax) < 3e-6:
            matches.append(s)
    assert matches, (
        x,
        y,
        d,
        zmin,
        zmax,
        [(s.Center.x, s.Center.y, s.Radius) for f, s in zcyl(body)],
    )
    return matches[0]


def plane_at(body, z):
    return [
        face
        for face in body.Faces
        if isinstance(face.Surface, Part.Plane)
        and abs(abs(face.Surface.Axis.z) - 1) < 1e-7
        and abs(face.CenterOfMass.z - z) < 3e-6
    ]


def first_hit(shape, w):
    at = V(*w["from_mm"])
    direction = V(*w["direction"])
    length = w["max_mm"]
    segment = Part.makeLine(at, at + direction * length)
    hits = []
    for f in shape.Faces:
        for v in f.section(segment).Vertexes:
            station = (v.Point - at).dot(direction)
            if station >= -1e-7:
                hits.append((station, f, v.Point))
    hits.sort(key=lambda entry: entry[0])
    assert hits
    if len(hits) > 1:
        assert hits[1][0] - hits[0][0] > 1e-6
    t, face, point = hits[0]
    close(t, w["distance_mm"])
    vclose(point, V(*w["hit_mm"]))
    u, v = face.Surface.parameter(point)
    vclose(face.normalAt(u, v), V(*w["outward"]))
    if w["surface"] == "plane":
        assert isinstance(face.Surface, Part.Plane)
    else:
        s = face.Surface
        assert isinstance(s, Part.Cylinder)
        close(s.Radius * 2, w["diameter_mm"])
        station = V(*w["axis_station_mm"])
        axis = V(*w["axis"])
        close(abs(s.Axis.dot(axis)), 1)
        close((station - s.Center).cross(s.Axis).Length, 0)
        close((V(*w["plane_intersection_mm"]) - station).cross(axis).Length, 0)


def check(folder):
    rev = folder.name != "baseline"
    indexing = -1 if folder.name == "indexed" else 1
    table_t, height, seat_d, pin_d = (18, 12, 14, 10) if rev else (14, 10, 12, 8)
    bottom = 2.25 if rev else 0
    assembly = load("tilted_fixture", folder)
    assert len(assembly.Solids) == 8
    bodies = []
    for solid in assembly.Solids:
        local = solid.copy()
        local.Placement = pose.inverse().multiply(local.Placement)
        bodies.append((local, solid))
    bed, plate, *rest = sorted(bodies, key=lambda pair: -pair[0].Volume)
    table = bed[0]
    payload = plate[0]
    assert plane_at(table, table_t) and plane_at(payload, table_t)
    assert plane_at(payload, table_t + height)
    bench_head_clearances = []
    for x in (-54, 54):
        for y in (-34, 34):
            cylinder(table, x, y, 6.6, 0, table_t)
            head = Part.makeCylinder(5, 6, V(x, y, table_t))
            gap = head.distToShape(payload)[0]
            close(gap, math.hypot(4, 4) - 5)
            bench_head_clearances.append(gap)
    for x in (-25, 25):
        cylinder(table, x, 0, 6, table_t - 8.5, table_t)
        cylinder(payload, x, 0, seat_d, table_t, table_t + height)
    for x, y in ((-12, -10), (8, 10), (18, -10)):
        cylinder(payload, x * indexing, y * indexing, 4, table_t, table_t + height)
    pin_evidence = []
    for x in (-25, 25):
        pin = next(
            s
            for s, _ in rest
            if abs(s.CenterOfMass.x - x) < 0.01 and s.BoundBox.ZMin < table_t - 0.1
        )
        bush = next(
            s
            for s, _ in rest
            if abs(s.CenterOfMass.x - x) < 0.01 and s.BoundBox.ZMin > table_t - 0.1
        )
        cylinder(pin, x, 0, 6, table_t - 8, table_t)
        cylinder(pin, x, 0, pin_d, table_t, table_t + 6)
        cylinder(bush, x, 0, seat_d, table_t, table_t + height)
        cylinder(bush, x, 0, pin_d + 0.04, table_t, table_t + height)
        distance = pin.distToShape(bush)[0]
        close(distance, 0.02)
        if x == 25:
            xs = sorted(
                f.CenterOfMass.x - x
                for f in pin.Faces
                if isinstance(f.Surface, Part.Plane)
                and abs(abs(f.Surface.Axis.x) - 1) < 1e-7
            )
            assert len(xs) == 2
            close(xs[0], -pin_d / 2 + 0.3)
            close(xs[1], pin_d / 2 - 0.3)
        pin_evidence.append(
            {
                "centre_x_mm": x,
                "nominal_radial_gap_mm": distance,
                "axial_location_land_mm": 6,
                "press_depth_mm": 8,
            }
        )
    for y in (-20, 20):
        screw = next(s for s, _ in rest if abs(s.CenterOfMass.y - y) < 0.01)
        floor = table_t + height - 4.5
        cylinder(screw, 0, y, 4, floor - 12, floor)
        cylinder(payload, 0, y, 8, floor, table_t + height)
        cylinder(payload, 0, y, 4.5, table_t, floor)
        cylinder(table, 0, y, 4, 0, table_t)
    r = obj(folder / "datum-payload.json")["result"]
    vclose(V(*r["frame_world"]["origin_mm"]), pose.multVec(V(-25, 0, table_t)))
    vclose(V(*r["frame_world"]["z"]), pose.Rotation.multVec(V(0, 0, 1)))
    vclose(V(*r["frame_world"]["x"]), pose.Rotation.multVec(V(1, 0, 0)))
    vclose(V(*r["frame_local"]["origin_mm"]), V(-25 * indexing, 0, bottom))
    vclose(V(*r["frame_local"]["x"]), V(indexing, 0, 0))
    source = load("payload", folder)
    assert plane_at(source, bottom) and plane_at(source, bottom + height)
    for role, shape in [("local", source), ("world", plate[1])]:
        sel = r["selection_" + role]
        for pick in (sel["plane"], sel["axis"], sel["clock"]["axis"]):
            first_hit(shape, pick)
    project = obj(folder / "project.json")
    active = r["source"]["step_asset"]
    hashes = sorted(
        hashlib.sha256(base64.b64decode(b)).hexdigest()
        for b in project["step_assets"].values()
    )
    assert active in hashes
    return {
        "variant": folder.name,
        "reopened_solids": len(assembly.Solids),
        "installed_table_top_mm": table_t,
        "local_supplier_bottom_mm": bottom,
        "installed_payload_height_mm": height,
        "supplier_register_seat_mm": seat_d,
        "pin_land_diameter_mm": pin_d,
        "registers": pin_evidence,
        "clamp_nominal_engagement_mm": 12 - height + 4.5,
        "payload_clock": indexing,
        "actual_source_sha256": active,
        "retained_source_hashes": hashes,
        "payload_mount_world_mm": r["frame_world"]["origin_mm"],
        "world_x": r["frame_world"]["x"],
        "world_z": r["frame_world"]["z"],
        "min_bench_head_payload_gap_mm": min(bench_head_clearances),
        "independently_intersected_trimmed_rays": 6,
    }


records = [check(root / k) for k in ("baseline", "revised", "indexed")]
(root / "independent-step.json").write_text(json.dumps(records, indent=2) + "\n")

repo = Path(__file__).resolve().parents[1]
base = obj(root / "baseline" / "project.json")
data = next(iter(base["step_assets"].values()))


def signature(s):
    return [
        (f.Surface.TypeId, [round(c, 5) for c in f.CenterOfMass], round(f.Area, 5))
        for f in s.Faces
    ]


with tempfile.TemporaryDirectory() as directory:
    original = Path(directory) / "master.step"
    original.write_bytes(base64.b64decode(data))
    fingerprint = signature(Part.read(str(original)))
    results = {}
    for variant in ("reordered", "extra-hole"):
        path = repo / "tests/fixtures" / ("pallet-" + variant + ".step")
        other = signature(Part.read(str(path)))
        if variant == "reordered":
            assert fingerprint != other and sorted(fingerprint) == sorted(other)
        else:
            assert len(other) == len(fingerprint) + 1
        results[variant] = {
            "original_face_count": len(fingerprint),
            "variant_face_count": len(other),
            "original_first_face": fingerprint[0],
            "variant_first_face": other[0],
            "same_face_multiset": sorted(fingerprint) == sorted(other),
            "same_traversal_order": fingerprint == other,
            "master_sha256": hashlib.sha256(path.read_bytes()).hexdigest(),
        }
    (root / "source-topology.json").write_text(json.dumps(results, indent=2) + "\n")
