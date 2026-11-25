"""Reopen CADex stage poses in FreeCAD and measure the two nominated moving gaps.

Run with FreeCAD's Python:
  python scripts/check-stage-workspace.py CADEX_EXE EMPTY_OUTPUT_FOLDER
"""
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
import FreeCAD
import Part


def run(exe, *args):
    process = subprocess.run([str(exe), *map(str, args)], capture_output=True)
    if process.returncode:
        raise RuntimeError((args, process.stdout.decode(), process.stderr.decode(errors="replace")))
    return json.loads(process.stdout)["result"]


def identify(solids, reference, count):
    matches = [s for s in solids if abs(s.Volume - reference.Volume) < 0.001]
    assert len(matches) == count, (reference.Volume, [s.Volume for s in solids], count)
    return matches


def main():
    exe, out = map(lambda s: Path(s).resolve(), sys.argv[1:])
    out.mkdir(parents=True, exist_ok=False)
    source = Path(__file__).resolve().parents[1] / "examples"
    proof = {"freecad": FreeCAD.Version()[:3], "occt": Part.OCC_VERSION, "stages": {}}
    for stroke in (60, 110):
        stage = out / f"X{stroke}"
        stage.mkdir()
        model = stage / "stage.json"
        model.write_bytes((source / "xy-stage.json").read_bytes())
        if stroke == 110:
            run(exe, "apply", model, source / "extend-xy-stage.json")
        run(exe, "apply", model, source / "inspect-stage-workspace.json")
        native = {name: run(exe, "check-report", model, name) for name in
                  ["instrument_slide_to_base", "instrument_slide_to_upper_bed"]}
        assert all(result["status"] == "certified" for result in native.values())
        definitions = {}
        for part in ["carrier", "x_bed", "y_bed"]:
            step = stage / (part + ".step")
            run(exe, "export", model, part, step)
            definitions[part] = Part.read(str(step)).Solids[0]
        document = json.loads(model.read_bytes())
        measurements = []
        for x in [0, stroke / 2, stroke]:
            for y in [0, 20, 40]:
                document["parameters"].update(x_position=x, y_position=y)
                pose = stage / f"x{x:g}-y{y}.json"
                pose.write_text(json.dumps(document), encoding="utf-8")
                step = pose.with_suffix(".step")
                run(exe, "export", pose, "xy_stage", step)
                solids = Part.read(str(step)).Solids
                assert len(solids) == 22 and all(s.isValid() for s in solids)
                upper = max(identify(solids, definitions["carrier"], 2), key=lambda s: s.BoundBox.ZMin)
                assert abs(upper.BoundBox.ZMin - 42) < 0.001
                measured = {}
                for name, fixed in [("instrument_slide_to_base", "x_bed"),
                                    ("instrument_slide_to_upper_bed", "y_bed")]:
                    bed = identify(solids, definitions[fixed], 1)[0]
                    distance = upper.distToShape(bed)[0]
                    cert = native[name]
                    assert distance + 1e-7 >= cert["lower_bound_mm"] >= cert["minimum_mm"]
                    measured[name] = distance
                measurements.append({"positions_mm": [x, y], "observed_gaps_mm": measured,
                                     "step_sha256": sha256(step.read_bytes()).hexdigest()})
        proof["stages"][stroke] = {"certificates": native, "readback": measurements}
    destination = out / "independent.json"
    destination.write_text(json.dumps(proof, indent=2), encoding="utf-8")
    print(destination)


if __name__ == "__main__":
    main()
