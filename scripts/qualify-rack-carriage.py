"""Issue both rack sizes, sample mesh phases, and read actual STEP and printed tool settings."""

import argparse
import concurrent.futures
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("cadex", type=Path)
parser.add_argument("source", type=Path)
parser.add_argument("output", type=Path)
parser.add_argument("--freecad-python", type=Path)
parser.add_argument("--jobs", type=int, default=2)
args = parser.parse_args()
cli, source, out = (p.resolve() for p in [args.cadex, args.source, args.output])
out.mkdir(parents=True, exist_ok=False)


def save(path, data):
    path.write_text(json.dumps(data, ensure_ascii=False, indent=2), encoding="utf-8")


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run(*args, ok=True):
    proc = subprocess.run([str(cli), *map(str, args)], capture_output=True)
    result = json.loads(proc.stdout)
    assert (proc.returncode == 0) == ok and result["ok"] == ok, (args, result)
    return result["result"] if ok else result


def guarded(project, ops, path, ok=True):
    before = digest(project)
    save(path, ops)
    check = run("apply", project, path, "--revision", before, ok=ok)
    if not ok:
        assert digest(project) == before
    return check


def assign(name, value):
    return {"op": "parameter.set", "name": name, "value": value}


def issue(case):
    name, m, travel, package = case
    folder = out / name
    folder.mkdir()
    project = folder / "design.json"
    shutil.copyfile(source, project)
    edits = []
    if m != 1.25:
        edits.append(assign("module", m))
    if travel != 0:
        edits.append(assign("travel", travel))
    if edits:
        evidence = guarded(project, edits, folder / "edit.json")
        save(folder / "validated-edit.json", evidence["validation"])
    report = run("check-report", project, "working_mesh")
    assert report["status"] == "passed", report
    save(folder / "mesh.json", report)
    if package:
        shop = folder / "shop"
        run("package", project, shop)
        audit = run("verify-package", shop, "--manufacturing")
        save(folder / "audit.json", audit)
        run("drawing-book", project, folder / "book.pdf")
        run(
            "capture",
            project,
            "rack_carriage",
            folder / "carriage.png",
            "--mode",
            "edges",
        )
        step = shop / "models/rack_carriage.step"
    else:
        step = folder / "assembly.step"
        run("export", project, "rack_carriage", step)
    print(f"{name}: {report['actual_clearance']['distance_mm']:.9f} mm", flush=True)
    return dict(name=name, module=m, travel=travel, path=str(step))


pi = 3.141592653589793
cases = [("Nominal", 1.25, 0, True), ("Revised", 1.5, 0, True)]
cases.extend(
    (name, 1.25, 1.25 * pi * fraction, False)
    for name, fraction in [
        ("QuarterPitch", 0.25),
        ("HalfPitch", 0.5),
        ("ThreeQuarterPitch", 0.75),
        ("OnePitch", 1),
    ]
)
cases.extend(
    [
        ("Midstroke", 1.25, 11.375, False),
        ("FullTravel", 1.25, 24, False),
        ("RevisedFull", 1.5, 24, False),
    ]
)
save(
    out / "source.json",
    dict(source_sha256=digest(source), executable_sha256=digest(cli)),
)
with concurrent.futures.ThreadPoolExecutor(max_workers=args.jobs) as pool:
    complete = list(pool.map(issue, cases))
save(out / "cases.json", complete)
baseline = out / "Nominal/design.json"
wrong = guarded(baseline, [assign("phase_adjust", 9)], out / "bad-index.json", ok=False)
assert {"index_phase", "solid_interference"} <= set(wrong["check"]["failed_criteria"])
save(out / "rejected-index.json", wrong)
overtravel = guarded(
    baseline, [assign("travel", 26)], out / "overtravel.json", ok=False
)
save(out / "rejected-travel.json", overtravel)
scripts = Path(__file__).resolve().parent
subprocess.run(
    [sys.executable, str(scripts / "check-rack-prints.py"), str(out)], check=True
)
if args.freecad_python:
    subprocess.run(
        [str(args.freecad_python), str(scripts / "check-rack-step.py"), str(out)],
        check=True,
    )
