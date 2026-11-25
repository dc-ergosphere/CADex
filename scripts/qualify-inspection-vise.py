"""Issue and independently inspect configured CADex vise orders using public CLI commands."""

import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("cadex", type=Path)
parser.add_argument("master", type=Path)
parser.add_argument("output", type=Path)
parser.add_argument(
    "--family", type=Path, help="Use an already issued family matching the master bytes"
)
parser.add_argument(
    "--freecad-python", type=Path, help="Python interpreter supplied with FreeCAD"
)
args = parser.parse_args()
cli, source, out = (v.resolve() for v in (args.cadex, args.master, args.output))
out.mkdir(parents=True, exist_ok=False)
family = args.family.resolve() if args.family else out / "family"


def save(name, data):
    (out / name).write_text(
        json.dumps(data, indent=2, ensure_ascii=False), encoding="utf-8"
    )


def run(*args, ok=True):
    proc = subprocess.run([str(cli), *map(str, args)], capture_output=True)
    data = json.loads(proc.stdout)
    assert (proc.returncode == 0) == ok and data["ok"] == ok, (args, data)
    return data["result"] if ok else data


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def apply(project, ops, tag, old, *flags, ok=True):
    save(tag + "-ops.json", ops)
    answer = run(
        "apply", project, out / (tag + "-ops.json"), "--revision", old, *flags, ok=ok
    )
    save(tag + ".json", answer)
    return answer


master = out / "master.json"
shutil.copyfile(source, master)
accepted = digest(master)
save("versions.json", {"master_sha256": accepted, "binary_sha256": digest(cli)})
if not args.family:
    save(
        "issue-family.json",
        run("package-family", master, family, "--expect", accepted, "--manufacturing"),
    )
assert (family / "family.json").read_bytes() == master.read_bytes()
save("verify-family.json", run("verify-family", family, "--manufacturing"))
save(
    "compare-variants.json",
    run(
        "compare-configurations",
        master,
        "ThinGauge",
        "WidePart",
        "--object",
        "inspection_vise",
    ),
)
cases = []
for variant, opening, width, height in [
    ("ThinGauge", 6, 40, 16),
    ("WidePart", 32, 48, 20),
]:
    folder = family / "variants" / variant
    project = folder / "design.json"
    cases.append(
        dict(
            name=variant,
            path=str(folder / "models/inspection_vise.step"),
            opening=opening,
            width=width,
            height=height,
        )
    )
    for command, more in [
        ("drawing-book", [out / (variant + "-book.pdf")]),
        ("threads", ["inspection_vise"]),
        ("interference", ["inspection_vise"]),
    ]:
        save(variant + "-" + command + ".json", run(command, project, *more))
    for check in (
        "working_opening",
        "lead_engagement",
        "thrust_endplay",
        "bridge_overtravel_margin",
    ):
        record = run("check-report", project, check)
        expected_status = (
            "certified" if check == "bridge_overtravel_margin" else "passed"
        )
        assert record["status"] == expected_status, (check, record)
        save(variant + "-" + check + ".json", record)
    for suffix, flags in [
        ("installed", []),
        ("service", ["--explode", "drive_service"]),
    ]:
        save(
            variant + "-" + suffix + ".json",
            run(
                "capture",
                project,
                "inspection_vise",
                out / (variant + "-" + suffix + ".png"),
                "--mode",
                "edges",
                *flags,
            ),
        )

# Open, mid-stroke and full travel; use the phase-coupled master, not a loose translation.
for tag, opening in [("Closed", 0), ("Mid", 13.125), ("Open", 40)]:
    project = out / (tag + ".json")
    shutil.copyfile(master, project)
    apply(
        project,
        [{"op": "parameter.set", "name": "opening", "value": opening}],
        tag + "-set",
        accepted,
    )
    path = out / (tag + ".step")
    run("export", project, "inspection_vise", path)
    save(tag + "-checks.json", run("validate", project)["checks"])
    cases.append(dict(name=tag, path=str(path), opening=opening, width=40, height=16))

# First reject an undersized thrust allowance on the actual installed geometry.
bad = [{"op": "parameter.set", "name": "hub_depth", "value": 16.25}]
fault = apply(master, bad, "rejected-socket-depth", accepted, ok=False)
assert (
    fault.get("check", {}).get("id") == "thrust_endplay" and digest(master) == accepted
), fault

good = [
    {
        "op": "configuration.put",
        "name": "WidePart",
        "configuration": {
            "parameters": {"opening": 32, "jaw_width": 50, "jaw_height": 20}
        },
    }
]
apply(master, good, "wider-insert-preview", accepted, "--preview")
assert digest(master) == accepted
apply(master, good, "wider-insert-commit", accepted)
revised = digest(master)
assert revised != accepted
stale = apply(master, good, "rejected-stale-revision", accepted, ok=False)
assert "revision mismatch" in stale["error"].lower() and digest(master) == revised
project = out / "RevisedWide.json"
run("configure", master, "WidePart", project, "--expect", revised)
path = out / "RevisedWide.step"
run("export", project, "inspection_vise", path)
run("export", project, "insert_shop", out / "RevisedWide-insert.pdf")
save("RevisedWide-checks.json", run("validate", project)["checks"])
cases.append(dict(name="RevisedWide", path=str(path), opening=32, width=50, height=20))
save("cases.json", cases)
save("family-path.json", str(family))
scripts = Path(__file__).resolve().parent
subprocess.run(
    [sys.executable, str(scripts / "check-vise-prints.py"), str(out)], check=True
)
if args.freecad_python:
    subprocess.run(
        [str(args.freecad_python), str(scripts / "check-vise-step.py"), str(out)],
        check=True,
    )
print(f"Verified {len(cases)} installations against {family}", flush=True)
