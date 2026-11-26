"""Compare both midstroke interchange files against the previously issued X60 at home.

Run with FreeCAD's Python: HOME.step A.step B.step report.json
"""
import base64
import hashlib
import json
import re
import sys
from collections import Counter
from pathlib import Path

import FreeCAD as App
import Import
import Part


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def expected_solids(home):
    doc = App.newDocument()
    try:
        Import.insert(str(home.resolve()), doc.Name)
        expected = {}
        groups = Counter()
        for obj in doc.Objects:
            if obj.TypeId != "Part::Feature":
                continue
            parent = obj.getParentGeoFeatureGroup().Label
            assert parent in {"xy_stage", "crosshead", "y_axis"}, parent
            x = 30 if parent != "xy_stage" else 0
            y = 20 if parent == "y_axis" and obj.Label.startswith("carrier") else 0
            groups[x, y] += 1
            body = obj.Shape.copy()
            body.Placement = obj.getGlobalPlacement()
            # Both spindles make a whole number of turns from home at X30/Y20.
            body.translate(App.Vector(x, y, 0))
            expected[parent + "/" + obj.Label] = body
        assert groups == {(0, 0): 8, (30, 0): 13, (30, 20): 1}, groups
        return expected
    finally:
        App.closeDocument(doc.Name)


def bounds(shape):
    b = shape.BoundBox
    return (b.XMin, b.YMin, b.ZMin, b.XMax, b.YMax, b.ZMax)


def compare(path, expected):
    candidates = list(Part.read(str(path.resolve())).Solids)
    assert len(candidates) == len(expected) == 22
    measured = {}
    for name, ref in expected.items():
        hits = [(i, body) for i, body in enumerate(candidates)
                if (body.CenterOfMass - ref.CenterOfMass).Length < 0.0001]
        assert len(hits) == 1, (name, len(hits))
        i, body = hits[0]
        candidates.pop(i)
        assert body.isValid(), name
        assert len(body.Faces) == len(ref.Faces) and len(body.Edges) == len(ref.Edges), name
        assert Counter(f.Surface.TypeId for f in body.Faces) == Counter(f.Surface.TypeId for f in ref.Faces), name
        errors = {
            "centre_mm": (body.CenterOfMass - ref.CenterOfMass).Length,
            "bounds_mm": max(abs(a-b) for a,b in zip(bounds(body), bounds(ref))),
            "area_mm2": abs(body.Area - ref.Area),
            "volume_mm3": abs(body.Volume - ref.Volume),
        }
        assert errors["bounds_mm"] < 0.0001, (name, errors)
        assert errors["area_mm2"] < 0.001 and errors["volume_mm3"] < 0.001, (name, errors)
        measured[name] = errors
    return {
        "file": path.name, "sha256": digest(path), "matched_valid_solids": len(measured),
        "maximum_absolute_differences": {key: max(v[key] for v in measured.values())
                                         for key in next(iter(measured.values()))},
    }


def check_inventor_lookup(step_path, rule_path, expected):
    """Repeat the rule's placed-volume/centre lookup with independent FreeCAD results."""
    text = rule_path.read_text(encoding="utf-8-sig")
    assert digest(step_path).upper() in text
    pattern = re.compile(
        r'^\s*AddLeaf\(\d+, DecodeLabel\("([^"]*)"\), DecodeLabel\("[^"]*"\), '
        r'([^,]+)R, New Double\(\) \{([^}]*)\}\)', re.MULTILINE)
    matched = {}
    for encoded, volume, coords in pattern.findall(text):
        occurrence = base64.b64decode(encoded).decode()
        volume = float(volume)
        centre = App.Vector(*(float(c.strip().removesuffix("R")) for c in coords.split(",")))
        hits = [name for name, solid in expected.items()
                if abs(solid.Volume-volume) <= max(0.05, 0.002*volume)
                and (solid.CenterOfMass-centre).Length < 0.1]
        assert len(hits) == 1 and occurrence not in matched, (occurrence, hits)
        matched[occurrence] = hits[0]
    assert len(matched) == len(set(matched.values())) == len(expected)
    return {"rule_sha256": digest(rule_path), "unique_occurrences_at_midstroke": len(matched)}


if __name__ == "__main__":
    home, a, b, report = map(Path, sys.argv[1:])
    expected = expected_solids(home)
    result = {
        "reader": {"FreeCAD": App.Version()[:3], "OCCT": Part.OCC_VERSION},
        "home_step_sha256": digest(home),
        "midstroke_offsets_from_home_mm": {"fixed_8": [0,0,0], "x_only_13": [30,0,0], "xy_carrier_1": [30,20,0]},
        "standard": compare(a, expected), "inventor_geometry": compare(b, expected),
        "inventor_lookup": check_inventor_lookup(b, b.with_name("Build mechanism.iLogicVb"), expected),
    }
    report.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(result))
