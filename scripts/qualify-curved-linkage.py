"""Exercise the public CLI on the two-pitch linkage. Supply a fresh output directory."""

from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import copy
import hashlib
import json
import math
import shutil
import subprocess
import sys

repo = Path(__file__).resolve().parents[1]
exe = Path(sys.argv[1]).resolve()
out = Path(sys.argv[2]).resolve()
out.mkdir(parents=True, exist_ok=True)


def save(path, data):
    path.write_text(json.dumps(data, indent=2) + "\n", encoding="utf8")


def load(path):
    return json.loads(path.read_bytes())


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def cmd(folder, label, *args, reject=False):
    proc = subprocess.run([str(exe), *map(str, args)], capture_output=True)
    result = json.loads(proc.stdout or proc.stderr)
    assert bool(proc.returncode) == reject, (label, result)
    save(folder / (label + ".json"), result)
    return result


def issue(pitch):
    folder = out / ("pitch" + str(pitch))
    folder.mkdir()
    doc = folder / "project.json"
    shutil.copyfile(repo / "examples/curved-linkage.json", doc)
    before = sha(doc)
    if pitch == 96:
        batch = repo / "examples/extend-curved-linkage.json"
        cmd(folder, "preview", "apply", doc, batch, "--revision", before, "--preview")
        assert sha(doc) == before
        cmd(folder, "commit", "apply", doc, batch, "--revision", before)
    p = load(doc)
    sk = p["parts"][0]["features"][0]["profile"]["sketch"]
    sketch = folder / "sketch-input.json"
    save(sketch, {"sketch": sk, "parameters": p["parameters"]})
    result = cmd(folder, "solved", "solve-sketch", sketch)["result"]
    assert (
        result["status"] == "fully_constrained"
        and result["rank"] == 24
        and result["dof"] == 0
    )
    assert -190 < result["curves"]["outlinefirst_arc"]["sweep_deg"] < -180
    assert all(abs(w["mismatch_deg"]) < 1e-5 for w in result["tangencies"].values())
    cmd(folder, "validation", "validate", doc)
    cmd(folder, "book", "drawing-book", doc, folder / "shop-book.pdf")
    cmd(
        folder,
        "capture",
        "capture",
        doc,
        "link_plate",
        folder / "plate.png",
        "--width",
        800,
        "--height",
        550,
    )
    cmd(folder, "package", "package", doc, folder / "package")
    cmd(folder, "verified", "verify-package", folder / "package", "--manufacturing")
    save(folder / "revisions.json", {"original": before, "issued": sha(doc)})


with ThreadPoolExecutor(max_workers=2) as pool:
    list(pool.map(issue, [72, 96]))
folder = out / "guards"
folder.mkdir()
doc = folder / "baseline.json"
shutil.copyfile(repo / "examples/curved-linkage.json", doc)
base = load(doc)
before = sha(doc)
results = []
for kind in ["underconstrained", "unsatisfied", "disconnected", "wrong-tangent-branch"]:
    part = copy.deepcopy(base["parts"][0])
    sk = part["features"][0]["profile"]["sketch"]
    if kind == "underconstrained":
        sk["constraints"] = [
            r for r in sk["constraints"] if r["id"] != "slotb1_tangent"
        ]
    elif kind == "unsatisfied":
        sk["constraints"].append(
            {
                "id": "conflicting_pitch",
                "kind": "distance",
                "a": "outlinea",
                "b": "outlineb",
                "value": 78,
            }
        )
    elif kind == "disconnected":
        chain = sk["loops"]["outline"]
        chain[0], chain[1] = chain[1], chain[0]
    else:
        # Fully fix the affected contact points to the prior solved sheet, then
        # request the opposite contact direction at one of those fixed points.
        solved = load(out / "pitch72/solved.json")["result"]
        for pt in ["outlinea1", "outlineb1"]:
            sk["constraints"].append(
                {
                    "id": pt + "_pinned",
                    "kind": "fix",
                    "point": pt,
                    "at": solved["points"][pt],
                }
            )
        next(rule for rule in sk["constraints"] if rule["id"] == "outlinea1_tangent")[
            "sense"
        ] = "opposed"
    commands = folder / (kind + "-edit.json")
    save(commands, [{"op": "put", "kind": "part", "item": part}])
    data = folder / (kind + "-sketch.json")
    save(data, {"sketch": sk, "parameters": base["parameters"]})
    solved = cmd(
        folder, kind + "-solve", "solve-sketch", data, reject=kind == "disconnected"
    )
    if kind != "disconnected":
        assert solved["result"]["status"] == (
            "underconstrained" if kind == "underconstrained" else "unsatisfied"
        )
    err = cmd(
        folder,
        kind + "-guard",
        "apply",
        doc,
        commands,
        "--revision",
        before,
        reject=True,
    )
    assert sha(doc) == before
    results.append(
        {
            "case": kind,
            "sha_before": before,
            "sha_after": sha(doc),
            "diagnostic": err["error"],
        }
    )
angle = 1e-6
r = 100000
points = {"c": [0, 0], "a": [r, 0], "b": [r * math.cos(angle), r * math.sin(angle)]}
sliver = {
    "points": points,
    "curves": {
        "sliver": {
            "kind": "arc",
            "from": "a",
            "to": "b",
            "center": "c",
            "radius": r,
            "sweep": "ccw",
        }
    },
    "constraints": [{"kind": "fix", "point": n, "at": pt} for n, pt in points.items()],
}
negative = folder / "near-degenerate.json"
save(negative, sliver)
err = cmd(folder, "near-degenerate-response", "solve-sketch", negative, reject=True)
assert "sagitta" in err["error"]
results.append(
    {
        "case": "near-degenerate",
        "nominal_sagitta_mm": 2 * r * math.sin(angle / 4) ** 2,
        "diagnostic": err["error"],
    }
)
save(folder / "summary.json", results)
