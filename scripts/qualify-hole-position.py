"""Check simulated planar center measurements against independent coordinates, PDF and SVG."""

import argparse
import csv
import hashlib
import json
import math
import shutil
import subprocess
import xml.etree.ElementTree as ET
from decimal import Decimal as D
from pathlib import Path

import fitz

ROOT = Path(__file__).resolve().parents[1]
SETUP = "installed_setup"
NS = {"s": "http://www.w3.org/2000/svg"}
# Design dimensions read from the original drill-block feature definitions.
CENTERS = {"H1": (60, 34), "H2": (56, 12), "H3": (22, 34), "H4": (12, 10)}
# Unit vectors of the independently specified synthetic instrument frame.
X = tuple(map(D, (".6", ".8", "0")))
Y = tuple(map(D, ("-.64", ".48", "-.6")))
Z = tuple(map(D, ("-.48", ".36", ".8")))
ORIGIN = tuple(map(D, ("325", "-145", "87.5")))


def rows(path):
    with path.open(encoding="utf-8", newline="") as f:
        return list(csv.DictReader(f))


def write_csv(path, records):
    with path.open("w", encoding="utf-8", newline="") as f:
        w = csv.DictWriter(f, fieldnames=list(records[0]), lineterminator="\n")
        w.writeheader()
        w.writerows(records)


def write_json(path, obj):
    path.write_text(json.dumps(obj, indent=2) + "\n", encoding="utf-8")


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def close(actual, expected, tol=1e-9):
    assert math.isclose(float(actual), float(expected), abs_tol=tol, rel_tol=0), (
        actual,
        expected,
    )


def nominal(label):
    x, y = CENTERS[label]
    return (y - 4, 72 - x)


def verify_plan(plan, angle):
    sin = math.sin(math.radians(angle))
    cos = math.cos(math.radians(angle))
    assert [r["hole"] for r in plan["targets"]] == list(CENTERS)
    assert plan["occurrence"] == "working_block"
    for target in plan["targets"]:
        hole = target["hole"]
        x, y = CENTERS[hole]
        expected = [120 + cos * x + 16 * sin, 25 + y, 40 - sin * x + 16 * cos]
        assert tuple(target["nominal_xy_mm"]) == nominal(hole)
        for a, b in zip(target["native_center_world_mm"], expected, strict=True):
            close(a, b)
        for a, b in zip(target["native_axis_world"], [-sin, 0, -cos], strict=True):
            close(a, b)


def check_result(record_path, svg_path, result):
    observations = {r["hole"]: r for r in rows(record_path) if r["record"] == "hole"}
    root = ET.parse(svg_path).getroot()
    scale = D(root.attrib["data-radial-full-scale-mm"])
    assert scale > 0
    geometry = {e.attrib["data-hole"]: e for e in root.findall("s:g", NS)}
    assert set(geometry) == set(CENTERS)
    assert result["record_sha256"] == sha(record_path)
    checks = {}
    for row in result["holes"]:
        label = row["hole"]
        tile = geometry[label]
        circle = tile.find("s:circle[@class='zone']", NS)
        arrow = tile.find("s:line[@class='observed']", NS)
        close(circle.attrib["r"], 59 * D(".10") / scale)
        raw = observations[label]
        if not all(raw[k] for k in "xyz"):
            assert row["status"] == "missing" and row["offset_xy_mm"] is None
            assert arrow is None
            checks[label] = {"status": "missing"}
            continue
        delta = tuple(D(raw[k]) - zero for k, zero in zip("xyz", ORIGIN, strict=True))
        u, v, h = [sum(a * b for a, b in zip(delta, axis)) for axis in (X, Y, Z)]
        px, py = nominal(label)
        dx, dy = u - px, v - py
        diameter = 2 * (dx * dx + dy * dy).sqrt()
        limit = D(".2")
        relation = (
            "inside"
            if diameter < limit
            else "outside" if diameter > limit else "on_limit"
        )
        assert row["limit_relation"] == relation
        close(row["registered_xy_mm"][0], u)
        close(row["registered_xy_mm"][1], v)
        close(row["offset_xy_mm"][0], dx)
        close(row["offset_xy_mm"][1], dy)
        close(row["datum_height_mm"], h)
        close(row["diametrical_position_mm"], diameter)
        close(row["margin_mm"], limit - diameter)
        close(D(arrow.attrib["x2"]) - D(arrow.attrib["x1"]), 59 * dx / scale)
        close(D(arrow.attrib["y1"]) - D(arrow.attrib["y2"]), 59 * dy / scale)
        checks[label] = {
            "dx": str(dx),
            "dy": str(dy),
            "height": str(h),
            "position": str(diameter),
            "limit_relation": relation,
        }
    with fitz.open(str(svg_path)) as doc:
        pix = doc[0].get_pixmap()
        assert pix.width > 500 and pix.height > 300
        # Check that the SVG renderer paints an unfilled tolerance ring and its vectors.
        assert pix.pixel(89 + 15, 185 + 12)[:3] == (255, 255, 255)
        colors = pix.color_count(colors=True)
        assert (
            colors.get(bytes.fromhex("28695a"), 0) > 15
        ), "Green tolerance rings missing"
        assert (
            colors.get(bytes.fromhex("125d83"), 0) > 15
        ), "In-tolerance vectors missing"
        pix.save(str(svg_path.with_suffix(".png")))
    return checks


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--cadex", "--exe", type=Path, required=True)
    ap.add_argument("--out", type=Path, required=True)
    args = ap.parse_args()
    exe, out = args.cadex.resolve(), args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)

    def cli(*cmd, success=True):
        proc = subprocess.run([str(exe), *map(str, cmd)], cwd=out, capture_output=True)
        obj = json.loads(proc.stdout)
        assert obj["ok"] == (proc.returncode == 0) == success, obj
        return obj

    src = out / "block.json"
    shutil.copyfile(ROOT / "examples/drill-block.json", src)
    cli("apply", src, ROOT / "examples/drill-position.json")
    plan = cli(
        "hole-position",
        src,
        SETUP,
        "--template",
        "blank.csv",
        "--coordinates",
        "measured-xyz",
    )["result"]
    verify_plan(plan, 30)
    assert plan["source_revision"] == sha(src)
    write_json(out / "plan.json", plan)
    cli("hole-map", src, SETUP, "--pdf", "setup.pdf", "--csv", "setup.csv")
    mapped = {
        r["hole"]: (D(r["x_mm"]), D(r["y_mm"]))
        for r in rows(out / "setup.csv")
        if r["record"] == "hole"
    }
    assert mapped == {k: nominal(k) for k in CENTERS}
    with fitz.open(str(out / "setup.pdf")) as doc:
        text = " ".join(doc[0].get_text().split())
        assert "Planar center position: diameter 0.2 mm" in text, text
        assert all(k + "*" in text for k in CENTERS)
        doc[0].get_pixmap().save(str(out / "setup.png"))
    static = out / "simulated-pass.csv"
    shutil.copyfile(ROOT / "examples/drill-position-simulated.csv", static)
    records = rows(static)
    assert records[0]["article"].startswith("SIMULATED")
    assert all(
        not any(r[k] for k in "xyz")
        for r in rows(out / "blank.csv")
        if r["record"].startswith("datum_") or r["record"] == "hole"
    )
    mixed = out / "simulated-mixed.csv"
    for r in records:
        if r["record"] == "form":
            r["article"] = "SIMULATED-POS-02"
        elif r["hole"] == "H3":
            r.update(x="310.1696", y="-96.2272", z="59.154")
        elif r["hole"] == "H4":
            r["y"] = ""
    write_csv(mixed, records)
    proof = {}
    for name, path, ok in [("pass", static, True), ("mixed", mixed, False)]:
        svg = out / f"{name}.svg"
        obj = cli(
            "hole-position", src, SETUP, "--readings", path, "--plot", svg, success=ok
        )
        write_json(out / f"{name}-report.json", obj)
        result = obj["result"]
        assert (
            result["in_tolerance"],
            result["out_of_tolerance"],
            result["missing"],
        ) == ((4, 0, 0) if ok else (2, 1, 1))
        proof[name] = check_result(path, svg, result)
    revised = out / "reoriented.json"
    data = json.loads(src.read_bytes())
    data["parameters"]["installation_tilt"] = 45
    write_json(revised, data)
    next_plan = cli("hole-position", revised, SETUP)["result"]
    verify_plan(next_plan, 45)
    write_json(out / "reoriented-plan.json", next_plan)
    stale = cli("hole-position", revised, SETUP, "--readings", static, success=False)
    assert "Stale source revision" in stale["error"]
    proof.update(
        source_sha256=sha(src),
        revised_sha256=sha(revised),
        stale_error=stale["error"],
        evidence="Simulated instrument readings; no physical article measured.",
    )
    write_json(out / "independent-checks.json", proof)
    print(json.dumps(proof, indent=2))


if __name__ == "__main__":
    main()
