"""Independently read both source STEP solids and a CADex material comparison in FreeCAD.

Usage with FreeCAD's Python:
  python check-material-comparison.py BEFORE.step AFTER.step REVIEW_DIR RESULT.json
"""
from hashlib import sha256
import json
from pathlib import Path
from random import Random
import sys
import FreeCAD
import Part


def read_solid(path):
    solids = Part.read(str(path)).Solids
    assert len(solids) == 1, path
    solid = solids[0]
    solid.check(True)
    assert solid.isClosed() and solid.isValid() and solid.Volume > 0, path
    return solid


def inside(solids, p):
    return any(s.BoundBox.isInside(p) and s.isInside(p, 1e-7, False) for s in solids)


def main():
    before_path, after_path, review, destination = map(Path, sys.argv[1:])
    before, after = read_solid(before_path), read_solid(after_path)
    record = json.loads((review / "report.json").read_bytes())
    assert record["format"] == "cadex-material-comparison/1"
    reference = {"added": after.cut(before), "removed": before.cut(after),
                 "retained": before.common(after)}
    regions, proof = {}, {}
    for name, independent in reference.items():
        region = record["regions"][name]
        issued = []
        for entry in region["step"]:
            path = review / entry["file"]
            assert sha256(path.read_bytes()).hexdigest() == entry["sha256"]
            issued.append(read_solid(path))
        volume = sum(s.Volume for s in issued)
        tolerance = 1e-5 + 1e-8 * independent.Volume
        assert abs(volume - independent.Volume) < tolerance, (name, volume, independent.Volume)
        assert abs(region["volume_mm3"] - volume) < tolerance
        # Independently match the integrated first moment of the region. STEP
        # readers may split or reorder a disconnected Boolean result.
        centre_error = 0.0
        if volume:
            centre = FreeCAD.Vector(0, 0, 0)
            for s in issued:
                centre += s.CenterOfMass * (s.Volume / volume)
            expected_centre = FreeCAD.Vector(0, 0, 0)
            for s in independent.Solids:
                expected_centre += s.CenterOfMass * (s.Volume / independent.Volume)
            centre_error = (centre - expected_centre).Length
            assert centre_error < 1e-4, (name, centre_error)
        regions[name] = issued
        proof[name] = {"issued_solids": len(issued), "independent_volume_mm3": independent.Volume,
                       "issued_volume_mm3": volume, "centre_error_mm": centre_error}
    bounds = before.BoundBox
    bounds.add(after.BoundBox)
    rng = Random(8901)
    samples = {name: 0 for name in [*regions, "empty"]}
    for _ in range(4500):
        p = FreeCAD.Vector(*(rng.uniform(lo - 0.1, hi + 0.1) for lo, hi in
                             [(bounds.XMin, bounds.XMax), (bounds.YMin, bounds.YMax),
                              (bounds.ZMin, bounds.ZMax)]))
        old, new = inside([before], p), inside([after], p)
        expected = "retained" if old and new else "removed" if old else "added" if new else "empty"
        for name, solids in regions.items():
            assert inside(solids, p) == (name == expected), (p, name, expected)
        samples[expected] += 1
    result = {"freecad": FreeCAD.Version()[:3], "occt": Part.OCC_VERSION, "regions": proof,
              "classified_samples": samples, "before_sha256": sha256(before_path.read_bytes()).hexdigest(),
              "after_sha256": sha256(after_path.read_bytes()).hexdigest()}
    destination.write_text(json.dumps(result, indent=2), encoding="utf-8")
    print(destination)


if __name__ == "__main__":
    main()
