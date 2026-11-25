"""Issue the rotary fixture, its guarded findings and independently reopenable assembly poses."""

from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import copy
import hashlib
import json
import shutil
import subprocess
import sys

repo = Path(__file__).resolve().parents[1]
exe = Path(sys.argv[1]).resolve()
out = Path(sys.argv[2]).resolve()
out.mkdir(parents=True, exist_ok=True)


def dump(path, data):
    path.write_text(json.dumps(data, indent=2) + "\n", encoding="utf8")


def run(*args, reject=False):
    cmd = subprocess.run([str(exe), *map(str, args)], capture_output=True)
    result = json.loads(cmd.stdout or cmd.stderr)
    assert bool(cmd.returncode) == reject, (args, result)
    return result


def save(label, *args, reject=False):
    result = run(*args, reject=reject)
    dump(out / (label + ".json"), result)
    return result


def checksum(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


source = out / "project.json"
shutil.copyfile(repo / "examples/rotary-index-fixture.json", source)
original = checksum(source)
project = json.loads(source.read_bytes())
reports = {}
save("validate", "validate", source)
for key, id in [("certified", "operating_sector"), ("repeated", "other_station")]:
    reports[key] = save(key, "check-report", source, id)["result"]
    assert reports[key]["status"] == "certified"
for label, interval, budget, status in [
    ("collision", [-50, 170], 65, "failed"),
    ("budget", [-50, 45], 2, "indeterminate"),
]:
    trial = copy.deepcopy(project)
    check = next(c for c in trial["checks"] if c["id"] == "operating_sector")
    check["rotation"]["from_deg"], check["rotation"]["to_deg"] = interval
    check["max_evaluations"] = budget
    diagnostic = out / (label + "-diagnostic-project.json")
    dump(diagnostic, trial)
    reports[label] = save(label, "check-report", diagnostic, "operating_sector")[
        "result"
    ]
    assert reports[label]["status"] == status
    batch = out / (label + "-edit.json")
    dump(batch, [{"op": "put", "kind": "check", "item": check}])
    rejected = save(
        label + "-refusal", "apply", source, batch, "--revision", original, reject=True
    )
    assert checksum(source) == original and status in rejected["error"]
save("book", "drawing-book", source, out / "shop-book.pdf")
save(
    "view",
    "capture",
    source,
    "index_station",
    out / "station.png",
    "--width",
    800,
    "--height",
    600,
)
save("package", "package", source, out / "package")
save("verified", "verify-package", out / "package", "--manufacturing")
assert checksum(source) == original
angles = sorted(
    {
        -50,
        5,
        60,
        115,
        170,
        7.5,
        *[s["angle_deg"] for r in reports.values() for s in r["samples"]],
    }
)
poses = out / "poses"
poses.mkdir()


def export(angle):
    design = copy.deepcopy(project)
    # Duplicate this installed station so a parameter edit does not rotate its twin.
    station = copy.deepcopy(
        next(a for a in design["assemblies"] if a["id"] == "index_station")
    )
    station["id"] = "active_index_station"
    station["parameters"]["angle_deg"] = angle
    design["assemblies"].append(station)
    root = next(a for a in design["assemblies"] if a["id"] == "index_fixture")
    next(i for i in root["instances"] if i["id"] == "left")["ref"] = station["id"]
    design["checks"] = []  # Inspection poses deliberately include collisions.
    name = format(angle, ".12g").replace("-", "minus").replace(".", "p")
    doc = poses / ("pose-" + name + ".json")
    step = poses / ("pose-" + name + ".step")
    dump(doc, design)
    run("export", doc, "index_fixture", step)
    return {
        "angle_deg": angle,
        "step": step.name,
        "document": doc.name,
        "sha256": checksum(step),
    }


with ThreadPoolExecutor(max_workers=3) as pool:
    dump(poses / "index.json", list(pool.map(export, angles)))
dump(
    out / "revision.json",
    {"revision_before_and_after_guarded_refusals": original, "pose_count": len(angles)},
)
