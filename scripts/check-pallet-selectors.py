"""Public CLI selector guards, hash preservation and topology/STEP substitutions."""

import base64
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys

repo = Path(__file__).resolve().parents[1]
exe = Path(sys.argv[1]).resolve()
out = Path(sys.argv[2]).resolve()
out.mkdir(parents=True, exist_ok=True)
base = repo / "examples/tooling-pallet.json"


def sha(b):
    return hashlib.sha256(b).hexdigest()


def load(p):
    return json.loads(p.read_bytes())


def dump(p, data):
    p.write_text(json.dumps(data, indent=2) + "\n", encoding="utf8")


def invoke(*args):
    r = subprocess.run([str(exe), *map(str, args)], capture_output=True)
    raw = r.stdout or r.stderr
    data = json.loads(raw)
    return r.returncode, data


def reject(case):
    name, field, change, required = case
    folder = out / name
    folder.mkdir()
    doc = folder / "project.json"
    shutil.copyfile(base, doc)
    old = sha(doc.read_bytes())
    part = next(s for s in load(doc)["parts"] if s["id"] == "table")
    if field == "features":
        part["features"] = [f for f in part["features"] if f["id"] != "register_seats"]
    else:
        node = part["datums"]["left"]
        *path, key = field.split("/")
        for k in path:
            node = node[k]
        node[key] = change
    commands = folder / "edit.json"
    dump(commands, [{"op": "put", "kind": "part", "item": part}])
    rc, err = invoke("apply", doc, commands, "--revision", old)
    assert rc != 0 and required.lower() in str(err).lower(), (name, err)
    assert sha(doc.read_bytes()) == old
    dump(folder / "response.json", err)
    return {
        "case": name,
        "revision_before": old,
        "revision_after": sha(doc.read_bytes()),
        "diagnostic": err["error"],
    }


cases = [
    ("turned-plane", "plane/outward", [0, 0, -1], "flipped"),
    ("edge", "plane/from", [60, 10, 48], "ambiguous"),
    ("short-ray", "axis/max_mm", 2, "misses"),
    ("removed-registers", "features", None, "outside"),
    ("wrong-material-side", "axis/sense", "shaft", "opposite"),
    ("parallel-clock", "clock", {"vector": [0, 0, 4]}, "parallel"),
    ("same-axis", "clock/axis/from", [-25, 0, 10], "same centre"),
]
with ThreadPoolExecutor(max_workers=3) as pool:
    failures = list(pool.map(reject, cases))
base_shape = load(base)
r, first = invoke("datum-report", base, "payload", "mount")
assert r == 0
original = first["result"]["source"]["step_asset"]
results = []
for variant in ("reordered", "extra-hole"):
    folder = out / variant
    folder.mkdir()
    doc = folder / "project.json"
    shutil.copyfile(base, doc)
    master = repo / "tests/fixtures" / ("pallet-" + variant + ".step")
    rc, imported = invoke("import-step", doc, "replacement", master)
    assert rc == 0, imported
    staged = load(doc)
    plate = next(p for p in staged["parts"] if p["id"] == "payload")
    plate["source"] = next(
        p["source"] for p in staged["parts"] if p["id"] == "replacement"
    )
    commands = folder / "edit.json"
    dump(
        commands,
        [
            {"op": "put", "kind": "part", "item": plate},
            {"op": "remove", "kind": "part", "id": "replacement"},
        ],
    )
    rc, edited = invoke("apply", doc, commands, "--revision", sha(doc.read_bytes()))
    assert rc == 0, edited
    rc, datum = invoke("datum-report", doc, "payload", "mount")
    assert rc == 0, datum
    actual = datum["result"]
    dump(folder / "selected.json", actual)
    assert actual["frame_local"] == first["result"]["frame_local"]
    h = sha(master.read_bytes())
    assert actual["source"]["step_asset"] == h and h != original
    assert base64.b64decode(load(doc)["step_assets"][original]) == base64.b64decode(
        base_shape["step_assets"][original]
    )
    results.append(
        {
            "variant": variant,
            "retained_original_sha256": original,
            "active_sha256": h,
            "frame_local": actual["frame_local"],
        }
    )
dump(out / "guards.json", failures)
dump(out / "substitutions.json", results)
