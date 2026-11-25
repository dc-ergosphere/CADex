"""Read two exported enclosure packages with FreeCAD; reconstruct the four flat plots from DXF."""

import argparse
import json
import math
from pathlib import Path
from xml.sax.saxutils import escape

import FreeCAD as App
import Part


def close(a, b, tol=1e-5):
    if isinstance(b, (list, tuple)):
        assert len(a) == len(b), (a, b)
        for actual, expected in zip(a, b):
            close(actual, expected, tol)
    else:
        assert abs(a - b) <= tol, (a, b, tol)


def dxf_entities(path):
    lines = path.read_text(encoding="ascii").splitlines()
    pairs = list(zip(map(int, lines[::2]), lines[1::2]))
    start = pairs.index((2, "ENTITIES")) + 1
    entities = []
    for code, value in pairs[start:]:
        if code == 0:
            if value == "ENDSEC":
                break
            entities.append((value, {}))
        else:
            row = entities[-1][1]
            row.setdefault(code, []).append(value)
            if entities[-1][0] == "LWPOLYLINE":
                if code == 10:
                    row.setdefault("vertices", []).append([float(value), 0.0, 0.0])
                elif code in (20, 42):
                    row["vertices"][-1][1 if code == 20 else 2] = float(value)
    return entities


def fixture_features(part):
    posts = [(x, y) for x in (12, 138) for y in (12, 88)]
    if part == "lid":
        return [("web", x + 3.3, y + 3.3, 3.4, 3.4, "u") for x, y in posts]
    return (
        [("web", x, y, 4.22, 4.22, "u") for x, y in posts]
        + [("web", x, y, 9, 4.5, "v") for x in (50, 100) for y in (25, 75)]
        + [("y_min", x, 8, 6.5, 6.5, "u") for x in (47.5, 102.5)]
        + [("x_max", y, 7, 12, 3, "u") for y in (20, 39, 58, 77)]
        + [("y_max", 75, 8, 8, 8, "u")]
    )


def plane_point(edge, u, outward, w, d):
    return {
        "x_min": (-outward, u),
        "x_max": (w + outward, u),
        "y_min": (u, -outward),
        "y_max": (u, d + outward),
    }[edge]


def read_dxf(path, out, title):
    circles, slots, bends, notes, svg = [], [], [], [], []
    outer, gross, holes, cut_length = None, 0.0, 0.0, 0.0
    for kind, row in dxf_entities(path):
        layer = row[8][0]

        def first(code):
            return float(row[code][0])

        if kind == "LWPOLYLINE":
            assert layer == "CUT" and int(first(70)) & 1
            pts = row["vertices"]
            segments = list(zip(pts, pts[1:] + pts[:1]))
            area, arcs = 0.0, []
            d = [f"M {pts[0][0]} {-pts[0][1]}"]
            for (x, y, b), (u, v, _) in segments:
                chord = math.hypot(u - x, v - y)
                area += (x * v - u * y) / 2
                if b:
                    close(b, 1.0)
                    r = chord / 2
                    area += math.pi * r * r / 2
                    cut_length += math.pi * r
                    arcs.append(((x + u) / 2, (y + v) / 2, r))
                    d.append(f"A {r} {r} 0 0 0 {u} {-v}")
                else:
                    cut_length += chord
                    d.append(f"L {u} {-v}")
            if arcs:
                assert len(arcs) == 2
                slots.append(arcs)
                holes += abs(area)
            else:
                assert outer is None
                outer, gross = pts, abs(area)
            svg.append('<path d="' + " ".join(d) + ' Z" />')
        elif kind == "CIRCLE":
            assert layer == "CUT"
            x, y, r = first(10), first(20), first(40)
            circles.append((x, y, r))
            holes += math.pi * r * r
            cut_length += 2 * math.pi * r
            svg.append(f'<circle cx="{x}" cy="{-y}" r="{r}"/>')
        elif kind == "LINE":
            assert layer in ("BEND_UP", "BEND_DOWN")
            x, y, u, v = first(10), first(20), first(11), first(21)
            bends.append((layer, (x, y), (u, v)))
            svg.append(
                f'<path d="M{x} {-y} L{u} {-v}" stroke="#166592" stroke-dasharray="2 1"/>'
            )
        elif kind == "TEXT":
            assert layer == "NOTES"
            x, y = first(10), first(20)
            notes.append(row[1][0])
            svg.append(
                f'<text x="{x}" y="{-y}" fill="#222" stroke="none" '
                f'font-family="sans-serif" font-size="2.4">{escape(row[1][0])}</text>'
            )
        else:
            raise AssertionError(f"unexpected DXF entity {kind}")
    xs, ys, _ = zip(*outer)
    lo, hi = (min(xs), min(ys)), (max(xs), max(ys))
    left, top = lo[0] - 4, -hi[1] - 6
    width, height = hi[0] - lo[0] + 8, hi[1] - lo[1] + 31
    out.write_text(
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}mm" height="{height}mm" '
        f'viewBox="{left} {top} {width} {height}"><title>{escape(title)}</title>'
        '<g fill="none" stroke="#232323" stroke-width=".35">'
        + "\n".join(svg)
        + "</g></svg>",
        encoding="utf-8",
    )
    return circles, slots, bends, notes, lo, hi, gross, holes, cut_length


def inspect_component(pkg, depth, part, output):
    body = part == "chassis"
    w, d, t, r, k, q, leg, sign = (
        (150, depth, 1.5, 3, 0.42, 3, 18.5, 1)
        if body
        else (156.6, depth + 6.6, 1.2, 2, 0.4, 3.5, 6, -1)
    )
    ba = math.pi / 2 * (r + k * t)
    flat = json.loads((pkg / "flats" / (part + ".json")).read_text())
    circles, slots, lines, notes, lo, hi, gross, loss, perimeter = read_dxf(
        pkg / "flats" / (part + ".dxf"),
        output / f"D{depth}-{part}.svg",
        f"{part} D{depth} mm",
    )
    solid = Part.read(str(pkg / "models" / (part + ".step")))
    assert len(solid.Solids) == 1 and solid.isValid()
    box = solid.BoundBox
    expected_z = (0, t + r + leg) if body else (-r - leg, t)
    close(
        [box.XMin, box.YMin, box.ZMin, box.XMax, box.YMax, box.ZMax],
        [-r - t, -r - t, expected_z[0], w + r + t, d + r + t, expected_z[1]],
    )
    close(lo, [-leg - ba] * 2)
    close(hi, [w + leg + ba, d + leg + ba])
    close(flat["flat_bounds_mm"], [lo, hi])
    close(flat["cut_length_mm"], perimeter)
    spans = 2 * (d - 2 * q) + 2 * (w - 2 * q)
    close(gross, w * d - 4 * q * q + spans * (leg + ba))
    assert len(lines) == len(flat["bends"]) == 4
    for i, (edge, extent) in enumerate(
        [("x_min", d), ("x_max", d), ("y_min", w), ("y_max", w)]
    ):
        number = f"B{i+1}"
        direction = "UP" if body else "DOWN"
        assert number in notes and any(
            m.startswith(f"{number} {edge}  {direction} 90") for m in notes
        )
        layer, p1, p2 = lines[i]
        assert layer == "BEND_" + direction
        close(p1, plane_point(edge, q, ba / 2, w, d))
        close(p2, plane_point(edge, extent - q, ba / 2, w, d))
        row = flat["bends"][i]
        assert (
            row["edge"] == edge
            and row["bend"] == i + 1
            and row["direction"] == direction
        )
        close(row["bend_length_mm"], extent - 2 * q)
        close(row["bend_allowance_mm"], ba)
        close(row["angle_deg"], sign * 90)
        close(row["inner_radius_mm"], r)
        # The four actual bend cylinders have their axes at the web tangencies.
        for radius in (r, r + t):
            possible = []
            for face in solid.Faces:
                surf = face.Surface
                if (
                    not isinstance(surf, Part.Cylinder)
                    or abs(surf.Radius - radius) > 1e-6
                ):
                    continue
                center = surf.Center
                tangent = plane_point(edge, 0, 0, w, d)
                idx = 0 if edge.startswith("x") else 1
                if (
                    abs(center[idx] - tangent[idx]) < 1e-5
                    and abs(center.z - (r + t if body else -r)) < 1e-5
                    and abs(abs(surf.Axis[1 - idx]) - 1) < 1e-6
                ):
                    possible.append(face.Area)
            assert len(possible) == 1, (edge, radius, possible)
            close(possible[0], math.pi / 2 * radius * (extent - 2 * q))
    rows = flat["punches"]
    features = fixture_features(part)
    assert len(rows) == len(features)
    max_witness_error = 0.0
    for row, (edge, u, v, length, diam, along) in zip(rows, features):
        radius = diam / 2

        def mapped(a, b, formed):
            if edge == "web":
                return (a, b, t) if formed else (a, b)
            if formed:
                x, y = plane_point(edge, a, r if body else r + t, w, d)
                return (x, y, r + t + b if body else -r - b)
            return plane_point(edge, a, ba + b, w, d)

        ctr = mapped(u, v, False)
        if length == diam:
            wanted = (*ctr, radius)
            match = next(x for x in circles if math.dist(x, wanted) < 1e-6)
            circles.remove(match)
        else:
            half = (length - diam) / 2
            targets = [
                (
                    *mapped(
                        u + s * half * (along == "u"),
                        v + s * half * (along == "v"),
                        False,
                    ),
                    radius,
                )
                for s in [-1, 1]
            ]
            match = next(
                s
                for s in slots
                if all(any(math.dist(a, b) < 1e-6 for a in s) for b in targets)
            )
            slots.remove(match)
        end_u, end_v = u + length / 2 * (along == "u"), v + length / 2 * (along == "v")
        surface = mapped(end_u, end_v, True)
        close(row["flat_boundary_witness_mm"], mapped(end_u, end_v, False))
        close(row["formed_marked_rim_witness_mm"], surface)
        vertex = Part.Vertex(App.Vector(*surface))
        err = min(edge.distToShape(vertex)[0] for edge in solid.Edges)
        assert err < 1e-5, (surface, err)
        max_witness_error = max(max_witness_error, err)
    assert not circles and not slots
    expected_loss = sum(
        math.pi * (diam / 2) ** 2 + (length - diam) * diam
        for _, _, _, length, diam, _ in features
    )
    close(loss, expected_loss)
    close(flat["blank_area_mm2"], gross - loss)
    close(
        solid.Volume,
        t
        * (
            w * d
            - 4 * q * q
            + spans * (leg + math.pi / 2 * (r + t / 2))
            - expected_loss
        ),
    )
    return {
        "blank_xy_mm": [hi[0] - lo[0], hi[1] - lo[1]],
        "net_cut_area_mm2": gross - loss,
        "bend_allowance_mm": ba,
        "bend_pairs_read": 4,
        "piercings_read": len(features),
        "largest_rim_witness_error_mm": max_witness_error,
        "formed_volume_mm3": solid.Volume,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("d100", type=Path)
    parser.add_argument("d125", type=Path)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    if not __debug__:
        raise RuntimeError("Run checks with Python assertions enabled")
    args.output.mkdir(parents=True, exist_ok=True)
    results = {}
    for depth, pkg in [(100, args.d100), (125, args.d125)]:
        results[depth] = {
            p: inspect_component(pkg, depth, p, args.output) for p in ("chassis", "lid")
        }
        assy = Part.read(str(pkg / "models/instrument_enclosure.step"))
        assert assy.isValid() and len(assy.Solids) == 14
        results[depth]["assembled_solids"] = len(assy.Solids)
    for part in ("chassis", "lid"):
        small, big = results[100][part], results[125][part]
        close(
            big["blank_xy_mm"], [small["blank_xy_mm"][0], small["blank_xy_mm"][1] + 25]
        )
    text = json.dumps(results, indent=2)
    (args.output / "enclosure-fabrication.json").write_text(text + "\n")
    print(text)


if __name__ == "__main__":
    main()
