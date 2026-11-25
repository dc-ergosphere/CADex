"""Independently measure two linkage STEP releases with FreeCAD's Python."""

from pathlib import Path
from collections import Counter, defaultdict
import math
import re
import json
import sys
import FreeCAD as App
import Part

output = Path(sys.argv[1])
V = App.Vector


def close(actual, expected, tol=2e-6):
    assert abs(actual - expected) < tol, (actual, expected, tol)


def size(v):
    return v.Length


def outward(edge, vertex):
    first, last = edge.FirstParameter, edge.LastParameter
    delta = (last - first) * 0.0001
    point = vertex.Point
    if size(edge.valueAt(first) - point) < 1e-6:
        t, inner = first, first + delta
    else:
        close(size(edge.valueAt(last) - point), 0)
        t, inner = last, last - delta
    tangent = edge.tangentAt(t)
    if tangent.dot(edge.valueAt(inner) - point) < 0:
        tangent = -tangent
    return tangent / tangent.Length


def track(wire, name, pitch):
    arcs = []
    lines = []
    incidents = defaultdict(list)
    for edge in wire.Edges:
        curve = edge.Curve
        if isinstance(curve, Part.Circle):
            assert abs(abs(curve.Axis.z) - 1) < 1e-8
            arcs.append(
                (
                    curve.Center.x,
                    curve.Center.y,
                    curve.Radius,
                    edge.Length / curve.Radius,
                )
            )
        else:
            assert isinstance(curve, Part.Line)
            lines.append(edge.Length)
        for v in edge.Vertexes:
            key = tuple(round(n, 5) for n in v.Point)
            incidents[key].append((edge, v))
    assert len(arcs) == len(lines) == 2 and len(incidents) == 4
    corners = []
    for key, pair in incidents.items():
        assert len(pair) == 2
        a, b = pair
        opposite = outward(a[0], a[1]).dot(outward(b[0], b[1]))
        close(opposite, -1, 3e-10)
        corners.append({"xyz_mm": key, "departure_tangent_dot": opposite})
    arcs.sort()
    if name == "outline":
        factor = 4 / pitch
        tangent = math.sqrt(pitch * pitch - 16)
        targets = [
            (0, 0, 14, math.pi + 2 * math.asin(factor)),
            (pitch, 0, 10, math.pi - 2 * math.asin(factor)),
        ]
        for x, r in [(0, 14), (pitch, 10)]:
            for side in [-1, 1]:
                assert any(
                    size(
                        V(*key)
                        - V(
                            x + r * factor, side * r * math.sqrt(1 - factor * factor), 6
                        )
                    )
                    < 2e-5
                    for key in incidents
                )
    else:
        targets = [(pitch / 3, 0, 3, math.pi), (2 * pitch / 3, 0, 3, math.pi)]
        tangent = pitch / 3
    for actual, wanted in zip(arcs, targets):
        for a, b in zip(actual, wanted):
            close(a, b)
    for length in lines:
        close(length, tangent)
    return {
        "straight_lengths_mm": lines,
        "arcs_center_x_y_radius_mm_sweep_rad": arcs,
        "junctions": corners,
    }


def inspect(root, pitch):
    file = root / "package/models/link_plate.step"
    text = file.read_text(encoding="ascii")
    entity_counts = {
        kind: len(re.findall(r"=\s*" + kind + r"\s*\(", text))
        for kind in ("CIRCLE", "LINE", "CYLINDRICAL_SURFACE", "EDGE_CURVE")
    }
    assert entity_counts["CIRCLE"] >= 12 and entity_counts["CYLINDRICAL_SURFACE"] == 6
    records = {
        int(key): record
        for key, record in re.findall(r"^#(\d+)\s*=\s*(.*?);", text, re.M | re.S)
    }

    def kind(record):
        return record.split("(", 1)[0].strip()

    def refs(record):
        return list(map(int, re.findall(r"#(\d+)", record)))

    edges = Counter()
    trim_geometry = set()
    for record in records.values():
        if kind(record) == "EDGE_CURVE":
            curve = records[refs(record)[2]]
            if kind(curve) in ("SURFACE_CURVE", "SEAM_CURVE"):
                curve = records[refs(curve)[0]]
            edges[kind(curve)] += 1
        if kind(record) == "PCURVE":
            representation = records[refs(record)[1]]
            representation_refs = refs(representation)
            assert (
                "GEOMETRIC_REPRESENTATION_CONTEXT(2)"
                in records[representation_refs[-1]]
            )
            trim_geometry.update(representation_refs[:-1])
    assert edges == {"LINE": 18, "CIRCLE": 12}, edges
    spline_curves = {
        key for key, record in records.items() if "B_SPLINE_CURVE" in record
    }
    assert spline_curves <= trim_geometry
    entity_counts["native_edge_geometry"] = dict(edges)
    entity_counts["surface_parameter_spline_curves"] = len(spline_curves)
    model = Part.read(str(file))
    assert model.isValid() and len(model.Solids) == 1
    solid = model.Solids[0]
    top = next(
        f
        for f in solid.Faces
        if isinstance(f.Surface, Part.Plane)
        and abs(f.CenterOfMass.z - 6) < 1e-6
        and abs(abs(f.Surface.Axis.z) - 1) < 1e-8
    )
    assert len(top.Wires) == 4
    wires = sorted(top.Wires, key=lambda w: -len(w.Edges) * 10000 - w.Length)
    outer = track(wires[0], "outline", pitch)
    slot = track(wires[1], "slot", pitch)
    bores = sorted(
        (w.Edges[0].Curve.Center.x, w.Edges[0].Curve.Radius * 2) for w in wires[2:]
    )
    assert len(bores) == 2
    for (x, d), (target, diam) in zip(bores, [(0, 12), (pitch, 8)]):
        close(x, target)
        close(d, diam)
    angle = math.asin(4 / pitch)
    hull_area = (
        24 * math.sqrt(pitch * pitch - 16)
        + (196 * (math.pi + 2 * angle) + 100 * (math.pi - 2 * angle)) / 2
    )
    area = hull_area - (2 * pitch + 9 * math.pi) - 52 * math.pi
    close(top.Area, area, 2e-5)
    close(solid.Volume, 6 * area, 1e-4)
    for actual, nom in [
        (model.BoundBox.XMin, -14),
        (model.BoundBox.XMax, pitch + 10),
        (model.BoundBox.YMin, -14),
        (model.BoundBox.YMax, 14),
    ]:
        close(actual, nom)
    return {
        "pitch_mm": pitch,
        "step_entity_counts": entity_counts,
        "solids": 1,
        "through_bores_center_x_diameter_mm": bores,
        "outer": outer,
        "slot": slot,
        "area_hand_mm2": area,
        "area_step_mm2": top.Area,
        "volume_hand_mm3": 6 * area,
        "volume_step_mm3": solid.Volume,
    }


records = [inspect(output / "pitch72", 72), inspect(output / "pitch96", 96)]
(output / "independent-step.json").write_text(json.dumps(records, indent=2) + "\n")
