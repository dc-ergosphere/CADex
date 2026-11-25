"""Exercise issued first-article forms with independent synthetic readings and PDF/CSV readback."""

import argparse
import csv
import hashlib
import json
import re
import shutil
import subprocess
from decimal import Decimal
from pathlib import Path

import fitz  # PyMuPDF, used only by this independent qualification.

ROOT = Path(__file__).resolve().parents[1]
SHEET = "inspection_detail"
# Inputs represent invented instrument observations for this exercise.
SYNTHETIC_A = {"C1": "76.03", "C2": "15.99", "C3": "5.02", "C4": "3.99", "C5": "90.10"}
SYNTHETIC_B = {"C1": "82.05", "C2": "16.03", "C3": "5.52", "C4": "3.98", "C5": "89.80"}
# Independent arithmetic inputs: print nominal and signed deviations.
LIMITS_A = {
    "C1": ("76", "-.1", ".05"),
    "C2": ("16", "-.03", ".03"),
    "C3": ("5", "0", ".04"),
    "C4": ("4", "-.02", "0"),
    "C5": ("90", "-.2", ".2"),
}
LIMITS_B = {**LIMITS_A, "C1": ("82", "-.1", ".05"), "C3": ("5.5", "0", ".02")}


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--exe", type=Path, required=True)
    ap.add_argument("--out", type=Path, required=True)
    args = ap.parse_args()
    exe = args.exe.resolve()
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)

    def cli(*argv, ok=True):
        result = subprocess.run([str(exe), *map(str, argv)], capture_output=True, check=False)
        body = json.loads(result.stdout)
        assert (result.returncode == 0) == ok and body["ok"] == ok, (argv, body)
        return body

    def save(name, value):
        (out / (name + ".json")).write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8")

    def record(folder, filename, values, *, omit=(), limits=None):
        with (folder / "readings.csv").open(encoding="utf-8", newline="") as f:
            reader = csv.DictReader(f)
            rows, fields = list(reader), reader.fieldnames
        rows[0]["article"] = "SYNTHETIC-" + filename
        rows[0]["inspector"] = "Simulation, CADex qualification"
        path = out / (filename + ".csv")
        with path.open("w", encoding="utf-8", newline="") as f:
            writer = csv.DictWriter(f, fieldnames=fields)
            writer.writeheader()
            for row in rows:
                marker = row["characteristic"]
                if marker in omit:
                    continue
                if marker:
                    row["reading"] = values.get(marker, "")
                    if limits and marker in limits:
                        row["upper_limit"] = limits[marker]
                writer.writerow(row)
        return path

    def cylinder_readback(folder):
        step = folder / "block.step"
        cli("export", folder / "design.json", "drill_block", step)
        text = step.read_text(encoding="ascii")
        entities = {key: value for key, value in re.findall(r"#(\d+)\s*=\s*([^;]+);", text, re.S)}
        cylinders = {}
        for value in entities.values():
            cylinder = re.fullmatch(r"CYLINDRICAL_SURFACE\('.*?',#(\d+),([^,)]+)\)", value)
            if not cylinder:
                continue
            frame = entities[cylinder[1]]
            origin = re.search(r"AXIS2_PLACEMENT_3D\('.*?',#(\d+)", frame)
            point = re.search(r"CARTESIAN_POINT\('.*?',\(([^)]+)\)", entities[origin[1]])
            x, y, _ = map(Decimal, point[1].split(","))
            cylinders.setdefault((x, y), set()).add(Decimal(cylinder[2]))
        return cylinders

    def readback(folder, expected, revision):
        with (folder / "readings.csv").open(encoding="utf-8", newline="") as f:
            rows = list(csv.DictReader(f))
        digest = hashlib.sha256((folder / "design.json").read_bytes()).hexdigest()
        assert all(r["source_revision"] == digest and r["drawing_revision"] == revision for r in rows)
        assert all(r["reading"] == "" for r in rows)
        assert rows[0]["record"] == "form" and len(rows) == len(expected) + 1
        with fitz.open(folder / "drawing.pdf") as drawing, fitz.open(folder / "inspection.pdf") as form:
            assert len(drawing) == len(form) == 1
            shop = drawing[0].get_text()
            page = form[0]
            assert digest in page.get_text() and "DB-103" in shop
            words = page.get_text("words")
            for row in rows[1:]:
                marker = row["characteristic"]
                nominal, minus, plus = map(Decimal, expected[marker])
                limits = (nominal, nominal + minus, nominal + plus)
                assert tuple(Decimal(row[k]) for k in ("nominal", "lower_limit", "upper_limit")) == limits
                unit = "deg" if marker == "C5" else "mm"
                assert row["unit"] == unit
                assert row["provenance"] == (
                    "native cylindrical face" if marker in ("C3", "C4") else "drawing projection"
                )
                assert f"[{marker}]" in shop
                # Independently locate the marker row and the nominal/lower/upper cells by PDF positions.
                mark = next(w for w in words if w[4] == f"[{marker}]")
                for left, right, answer in zip((155, 181, 207), (181, 207, 233), limits):
                    cell = [
                        w[4] for w in words if left < w[0] * 25.4 / 72 < right and abs(w[1] - mark[1]) < 2
                    ]
                    assert len(cell) == 1 and Decimal(cell[0]) == answer, (marker, cell, answer)
                text = f"{float(plus):+g}/{float(minus):+g} [{marker}]"
                assert text in shop, (marker, text, shop)
            # Inspect the source print's angular annotation and its actual vector arc.
            shop_page = drawing[0]
            angle_text = next(
                fitz.Rect(span["bbox"])
                for block in shop_page.get_text("dict")["blocks"]
                for line in block.get("lines", [])
                for span in line["spans"]
                if "[C5]" in span["text"]
            )
            arc = next(
                d
                for d in shop_page.get_drawings()
                if d["rect"].x0 > shop_page.rect.width / 2
                and len(d["items"]) > 10
                and abs(d["rect"].width * 25.4 / 72 - 28) < 0.01
                and abs(d["rect"].height * 25.4 / 72 - 28) < 0.01
            )
            for kind, start, end in arc["items"]:
                assert kind == "l"
                assert not any(angle_text.contains(start + (end - start) * (i / 10)) for i in range(11))
            shop_page.get_pixmap(matrix=fitz.Matrix(1, 1)).save(folder / "shop-print-readback.png")
            pix = page.get_pixmap(matrix=fitz.Matrix(1.25, 1.25))
            pix.save(folder / "print-readback.png")
        cylinders = cylinder_readback(folder)
        pilot, register = cylinders[(12, 10)], cylinders[(37, 14)]
        assert pilot == {Decimal(expected["C3"][0]) / 2} and register == {Decimal(expected["C4"][0])}
        return {
            "source_revision": digest,
            "drawing_revision": revision,
            "independent_limits": expected,
            "native_cylinders_from_step_mm": {
                "pilot_radius": str(next(iter(pilot))),
                "register_radius": str(next(iter(register))),
            },
        }

    project = out / "working.json"
    shutil.copyfile(ROOT / "examples/drill-block.json", project)
    cli("apply", project, ROOT / "examples/drill-inspection.json")
    a, b = out / "issued-A", out / "issued-B"
    cli("inspection-form", project, SHEET, a)
    result = {"synthetic": True, "A": readback(a, LIMITS_A, "A")}
    a_record = out / "synthetic-A.csv"
    shutil.copyfile(ROOT / "examples/drill-inspection-synthetic-A.csv", a_record)
    with a_record.open(encoding="utf-8", newline="") as f:
        supplied = {
            r["characteristic"]: r["reading"] for r in csv.DictReader(f) if r["record"] == "characteristic"
        }
    assert supplied == SYNTHETIC_A
    passed = cli("inspection-report", project, SHEET, a_record)["result"]
    assert passed["in_tolerance"] == 5 and passed["article"] == "SYNTHETIC-DB103-A-001"
    assert passed["record_sha256"] == hashlib.sha256(a_record.read_bytes()).hexdigest()
    save("synthetic-A-result", passed)

    spec = json.loads(project.read_text(encoding="utf-8"))
    sheet = next(s for s in spec["drawings"] if s["id"] == SHEET)
    sheet["revision"] = "B"
    commands = [
        {"op": "parameter.set", "part": "drill_block", "name": k, "value": v}
        for k, v in {"body_width": 82, "pilot_size": 5.5, "pilot_upper": 0.02}.items()
    ]
    commands.append({"op": "put", "kind": "drawing", "item": sheet})
    save("revision-B-edit", commands)
    cli("apply", project, out / "revision-B-edit.json")
    stale = cli("inspection-report", project, SHEET, a_record, ok=False)
    assert "Stale source revision" in stale["error"]
    assert cli("inspection-report", a / "design.json", SHEET, a_record)["result"]["passed"]
    cli("inspection-form", project, SHEET, b)
    result["B"] = readback(b, LIMITS_B, "B")
    assert result["A"]["source_revision"] != result["B"]["source_revision"]
    b_record = record(b, "synthetic-B", SYNTHETIC_B)
    passed = cli("inspection-report", project, SHEET, b_record)["result"]
    assert passed["in_tolerance"] == 5
    save("synthetic-B-result", passed)

    bad = record(
        b, "synthetic-B-exceptions", {**SYNTHETIC_B, "C1": "82.050000000000000001", "C3": "5.49"}, omit=["C2"]
    )
    exception = cli("inspection-report", project, SHEET, bad, ok=False)["result"]
    assert [exception[k] for k in ("in_tolerance", "out_of_tolerance", "missing")] == [2, 2, 1]
    assert {s["id"]: s.get("side") for s in exception["characteristics"] if s.get("side")} == {
        "C1": "high",
        "C3": "low",
    }
    save("synthetic-B-exceptions-result", exception)
    tampered = record(b, "synthetic-edited-limit", SYNTHETIC_B, limits={"C3": "6"})
    damaged = cli("inspection-report", project, SHEET, tampered, ok=False)
    assert "differ from the issued" in damaged["error"]
    result["controls"] = {
        "stale_revision": stale["error"],
        "edited_limit": damaged["error"],
        "out_of_tolerance": 2,
        "missing": 1,
    }
    save("qualification", result)
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
