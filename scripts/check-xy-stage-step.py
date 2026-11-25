"""Read the two released stage packages in FreeCAD's Python environment.

Usage: python check-xy-stage-step.py PATH-TO-X60-PACKAGE PATH-TO-X110-PACKAGE
Optional third directory: eight public-CLI corner exports named X60_0_40.step, etc.
"""

import json
import math
import sys
from pathlib import Path

import FreeCAD
import Part


def near(actual, wanted, tolerance=1e-5):
    if not math.isclose(actual, wanted, abs_tol=tolerance, rel_tol=0.0):
        raise ValueError(f"Expected {wanted}, measured {actual}")


def bounds(shape):
    b = shape.BoundBox
    return [b.XMin, b.YMin, b.ZMin, b.XMax, b.YMax, b.ZMax]


def check_root(shape, stroke, x, y):
    assert len(shape.Solids) == 22 and shape.isValid()
    expected = [-22, -72, 0, max(stroke + 60, 30 + x + 39), 50, 69]
    for measured, value in zip(bounds(shape), expected):
        near(measured, value)
    pattern = []
    for face in shape.Faces:
        s = face.Surface
        if isinstance(s, Part.Cylinder) and abs(s.Radius - 2.0) < 1e-6:
            if abs(s.Axis.z) > 0.999999 and abs(face.BoundBox.ZMax - 68) < 1e-5:
                pattern.append((round(s.Center.x, 4), round(s.Center.y, 4)))
    expected_pattern = sorted((30 + x + a, -20 + y + b)
                              for a in [-12.5, 12.5] for b in [-12.5, 12.5])
    assert sorted(pattern) == expected_pattern, (pattern, expected_pattern)


def main():
    nominal, extended = (Path(arg) for arg in sys.argv[1:3])
    corners = Path(sys.argv[3]) if len(sys.argv) > 3 else None
    report = {"freecad": FreeCAD.Version()[:3], "occt": Part.OCC_VERSION, "models": {}}
    quantities = {"carrier": 2, "keeper": 2, "screw_m4_12": 8, "thrust_washer": 2,
                  "x_bed": 1, "y_bed": 1, "x_rail": 2, "y_rail": 2,
                  "x_spindle": 1, "y_spindle": 1}
    upper = None
    for stroke, package in [(60, nominal), (110, extended)]:
        files = sorted((package / "models").glob("*.step"))
        assert len(files) == 13, files
        shapes = {f.stem: Part.read(str(f)) for f in files}
        for name, shape in shapes.items():
            assert shape.isValid() and all(s.isClosed() and s.Volume > 0 for s in shape.Solids), name
            expected = {"xy_stage": 22, "y_axis": 13, "crosshead": 14}.get(name, 1)
            assert len(shape.Solids) == expected, (name, len(shape.Solids))
        root = shapes["xy_stage"]
        check_root(root, stroke, 0, 0)
        expected_volume = sum(shapes[n].Volume * q for n, q in quantities.items())
        near(root.Volume, expected_volume, tolerance=1e-3)
        for name, length in [("x_bed", stroke + 60), ("x_rail", stroke + 55.8),
                             ("x_spindle", stroke + 77.5)]:
            near(shapes[name].BoundBox.XLength, length)
        ysig = [(n, shapes[n].Volume, bounds(shapes[n])) for n in sorted(shapes)
                if n.startswith("y_") or n in ["carrier", "keeper"]]
        if upper is not None:
            for (n1, v1, b1), (n2, v2, b2) in zip(upper, ysig):
                assert n1 == n2
                near(v1, v2)
                for q1, q2 in zip(b1, b2):
                    near(q1, q2)
        upper = ysig
        sample = {"models": len(files), "installed_solids": len(root.Solids),
                  "total_volume_mm3": root.Volume, "bounds_mm": bounds(root), "corners": []}
        if corners:
            for x in (0, stroke):
                for y in (0, 40):
                    shape = Part.read(str(corners / f"X{stroke}_{x}_{y}.step"))
                    check_root(shape, stroke, x, y)
                    near(shape.Volume, root.Volume, tolerance=1e-3)
                    sample["corners"].append([x, y])
        report["models"][stroke] = sample
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
