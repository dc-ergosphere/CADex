"""Check a transverse hole at a tangent exit with FreeCAD's Python.

Usage: python check-cross-drilled-pin.py CADEX_EXE NEW_OUTPUT_DIRECTORY
"""
from hashlib import sha256
import json
import math
from pathlib import Path
import subprocess
import sys

import FreeCAD
import Part


def run(exe, *args):
    proc = subprocess.run([str(exe), *map(str, args)], capture_output=True, check=True)
    return json.loads(proc.stdout)["result"]


def removed_volume(depth, offset):
    # At each Y station, integrate the drill chord along X against the
    # intersection length of its Z interval with the original round rod.
    def section(theta):
        y = offset + math.sin(theta)
        half_z = math.sqrt(3**2 - y**2)
        length = max(0, min(half_z, 3) - max(-half_z, 3 - depth))
        return 2 * math.cos(theta)**2 * length
    segments = 8192
    delta = math.pi / segments
    values = [section(-math.pi / 2 + i * delta) for i in range(segments + 1)]
    return delta / 3 * (values[0] + values[-1] + 4 * sum(values[1:-1:2]) + 2 * sum(values[2:-1:2]))


def main():
    exe, out = map(lambda s: Path(s).resolve(), sys.argv[1:])
    out.mkdir(parents=True)
    results = []
    for label, depth, offset in [("tangent", 6, 0), ("floor", 5.95, 0),
                                 ("blind", 4, 0), ("eccentric", 6, 0.30)]:
        project = {"format": "cadex/1", "units": "mm", "parts": [{"id": "pin", "features": [
            {"id": "bar", "op": "cylinder", "axis": [1, 0, 0], "diameter": 6, "length": 91},
            {"id": "drill", "op": "holes", "axis": [0, 0, -1], "diameter": 2,
             "centers": [[85, offset, 3]], "depth": depth}]}]}
        doc, step = out / (label + ".json"), out / (label + ".step")
        doc.write_text(json.dumps(project, indent=2) + "\n")
        run(exe, "export", doc, "pin", step)
        solids = Part.read(str(step)).Solids
        assert len(solids) == 1
        shape = solids[0]
        shape.check(True)
        assert shape.isClosed() and shape.isValid()
        cylinders = [f.Surface for f in shape.Faces if type(f.Surface).__name__ == "Cylinder"]
        assert sorted(c.Radius for c in cylinders) == [1, 3]
        hole = next(c for c in cylinders if c.Radius == 1)
        assert abs(hole.Axis.z) > 1 - 1e-10
        assert math.hypot(hole.Center.x - 85, hole.Center.y - offset) < 1e-8
        floors = [f.CenterOfMass.z for f in shape.Faces if type(f.Surface).__name__ == "Plane"
                  and abs(f.Surface.Axis.z) > 1 - 1e-8]
        assert len(floors) == int(depth < 6)
        if floors:
            assert abs(floors[0] - (3 - depth)) < 1e-8
            p = FreeCAD.Vector(85, offset, 3 - depth - 0.01)
            assert shape.isInside(p, 1e-7, False)
        expected = math.pi * 9 * 91 - removed_volume(depth, offset)
        assert abs(shape.Volume - expected) < 0.001, (label, shape.Volume, expected)
        results.append({"case": label, "depth_mm": depth, "lateral_offset_mm": offset,
                        "cylinder_radii_mm": [1, 3], "bottom_planes_z_mm": floors,
                        "integrated_volume_mm3": expected, "step_volume_mm3": shape.Volume,
                        "step_sha256": sha256(step.read_bytes()).hexdigest()})
    (out / "independent.json").write_text(json.dumps({"occt": Part.OCC_VERSION,
        "exe_sha256": sha256(exe.read_bytes()).hexdigest(), "cases": results}, indent=2) + "\n")


if __name__ == "__main__":
    main()
