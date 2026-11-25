"""Issue the reversible pallet's baseline, changed and indexed packages in an empty directory.

python scripts/qualify-pallet.py PATH_TO_CADEX OUTPUT_DIRECTORY
"""

from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
import base64
import hashlib
import json
import shutil
import subprocess
import sys

repo = Path(__file__).resolve().parents[1]
exe = Path(sys.argv[1]).resolve()
out = Path(sys.argv[2]).resolve()
out.mkdir(parents=True, exist_ok=True)


def dump(p, v):
    p.write_text(json.dumps(v, indent=2) + "\n", encoding="utf8")


def read(p):
    return json.loads(p.read_bytes())


def sha(data):
    return hashlib.sha256(data).hexdigest()


def cad(folder, label, *args, failure=False):
    proc = subprocess.run([str(exe), *map(str, args)], capture_output=True)
    if failure:
        assert proc.returncode, label
        obj = {
            "returncode": proc.returncode,
            "diagnostic": proc.stderr.decode(errors="replace").strip(),
            "stdout": proc.stdout.decode(errors="replace").strip(),
        }
    else:
        assert proc.returncode == 0, (
            label,
            proc.stderr.decode(errors="replace"),
            proc.stdout[-800:],
        )
        obj = json.loads(proc.stdout)
    dump(folder / (label + ".json"), obj)
    return obj


def issue(name):
    folder = out / name
    folder.mkdir()
    doc = folder / "project.json"
    shutil.copyfile(repo / "examples/tooling-pallet.json", doc)
    if name != "baseline":
        master = repo / "tests/fixtures/pallet-revised.step"
        before = read(doc)
        source_hash = sha(master.read_bytes())
        cad(folder, "import", "import-step", doc, "incoming", master)
        staged = read(doc)
        incoming = next(s for s in staged["parts"] if s["id"] == "incoming")
        assert source_hash in staged["step_assets"]
        part = next(s for s in before["parts"] if s["id"] == "payload")
        old_hash = part["source"]["step_asset"]
        assert base64.b64decode(staged["step_assets"][old_hash]) == base64.b64decode(
            before["step_assets"][old_hash]
        )
        part["source"] = incoming["source"]
        assert part["source"]["step_asset"] == source_hash
        params = {
            "table_t": 18,
            "register_diameter": 10,
            "bush_od": 14,
            "payload_height": 12,
            "install_side": -1 if name == "indexed" else 1,
        }
        edits = [
            {"op": "parameter.set", "name": k, "value": v} for k, v in params.items()
        ]
        edits.extend(
            [
                {"op": "put", "kind": "part", "item": part},
                {"op": "remove", "kind": "part", "id": "incoming"},
            ]
        )
        for drawing in staged["drawings"]:
            # Advance print identity on the issued revised or indexed assembly.
            drawing["revision"] = "B"
            edits.append({"op": "put", "kind": "drawing", "item": drawing})
        changes = folder / "changes.json"
        dump(changes, edits)
        revision = sha(doc.read_bytes())
        cad(
            folder,
            "preview",
            "apply",
            doc,
            changes,
            "--revision",
            revision,
            "--preview",
        )
        assert sha(doc.read_bytes()) == revision
        cad(folder, "commit", "apply", doc, changes, "--revision", revision)
        assert (
            base64.b64decode(read(doc)["step_assets"][source_hash])
            == master.read_bytes()
        )
        dump(
            folder / "masters.json",
            {
                "source_original_sha256": old_hash,
                "source_active_sha256": source_hash,
                "revision_before_preview": revision,
                "revision_after_change": sha(doc.read_bytes()),
            },
        )
    cad(folder, "checks", "validate", doc)
    for label, path, datum in [
        ("payload", "plate", "mount"),
        ("bed", "bed", "left"),
        ("round", "primary", "shoulder"),
        ("diamond", "secondary", "shoulder"),
        ("sleeve", "sleeve_left", "seat"),
        ("screw", "clamp_near", "seat"),
    ]:
        cad(
            folder,
            "datum-" + label,
            "datum-report",
            doc,
            "tilted_fixture",
            datum,
            "--occurrence",
            "station/" + path,
        )
    cad(folder, "tree", "tree", doc, "payload")
    cad(folder, "book", "drawing-book", doc, folder / "shop-book.pdf")
    cad(
        folder,
        "installed-view",
        "capture",
        doc,
        "tilted_fixture",
        folder / "installed.png",
        "--width",
        800,
        "--height",
        650,
    )
    cad(
        folder,
        "capture-payload",
        "capture",
        doc,
        "tilted_fixture",
        folder / "payload.png",
        "--occurrence",
        "station/plate",
        "--width",
        650,
        "--height",
        460,
    )
    cad(folder, "package", "package", doc, folder / "package")
    cad(
        folder, "package-check", "verify-package", folder / "package", "--manufacturing"
    )


with ThreadPoolExecutor(max_workers=3) as pool:
    list(pool.map(issue, ("baseline", "revised", "indexed")))
