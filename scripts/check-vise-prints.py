"""Read the actual vise PDF sheets, drawing books, service evidence and order CSVs."""

import csv
import json
import math
from pathlib import Path
import re
import sys

import fitz


def segment_rectangle_gap(a, b, rect):
    dx, dy = b.x - a.x, b.y - a.y
    low, high = 0.0, 1.0
    for p, q in [
        (-dx, a.x - rect.x0),
        (dx, rect.x1 - a.x),
        (-dy, a.y - rect.y0),
        (dy, rect.y1 - a.y),
    ]:
        if p == 0.0:
            if q < 0:
                break
        elif p < 0:
            low = max(low, q / p)
        else:
            high = min(high, q / p)
    else:
        if low <= high:
            return 0.0
    dist = min(
        math.hypot(
            v.x - min(rect.x1, max(rect.x0, v.x)), v.y - min(rect.y1, max(rect.y0, v.y))
        )
        for v in (a, b)
    )
    length2 = dx * dx + dy * dy
    if length2:
        for c in (rect.tl, rect.tr, rect.br, rect.bl):
            t = min(1.0, max(0.0, ((c.x - a.x) * dx + (c.y - a.y) * dy) / length2))
            dist = min(dist, math.hypot(c.x - a.x - t * dx, c.y - a.y - t * dy))
    return dist


def thread_label_gap(page):
    rects = [
        fitz.Rect(s["bbox"])
        for b in page.get_text("dict")["blocks"]
        for line in b.get("lines", [])
        for s in line["spans"]
        if " FULL FROM " in s["text"]
    ]
    assert len(rects) == 1
    rect = rects[0]
    gaps = []
    for path in page.get_drawings():
        for item in path["items"]:
            if item[0] == "l":
                gaps.append(segment_rectangle_gap(item[1], item[2], rect))
            elif item[0] == "re":
                corners = [item[1].tl, item[1].tr, item[1].br, item[1].bl]
                gaps.extend(
                    segment_rectangle_gap(c, corners[(i + 1) % 4], rect)
                    for i, c in enumerate(corners)
                )
    return min(gaps) * 25.4 / 72


def inspect(pdf, expected):
    with fitz.open(pdf) as doc:
        assert len(doc) == len(expected), (pdf, len(doc))
        text = []
        for page, mark in zip(doc, expected):
            current = " ".join(page.get_text().split())
            assert (
                mark in current
                and "Third-angle" in current
                and len(page.get_drawings()) > 12
            ), (pdf, mark)
            for word in page.get_text("words"):
                assert page.rect.contains(fitz.Rect(word[:4])), (pdf, word)
            text.append(current)
    return text


def main(out):
    family = Path(json.loads((out / "family-path.json").read_bytes()))
    expected_qty = {
        "bearing_bridge": 1,
        "guide_rod": 2,
        "handwheel": 1,
        "insert_screw": 6,
        "jaw_insert": 2,
        "lead_spindle": 1,
        "sliding_jaw": 1,
        "spring_pin": 3,
        "vise_base": 1,
    }
    results = []
    for name, opening, width, height in [
        ("ThinGauge", 6, 40, 16),
        ("WidePart", 32, 48, 20),
    ]:
        folder = family / "variants" / name
        insert = f"IV-204-W{width}-H{height}"
        table = [
            ("assembly_print", f"IV-100-W{width}"),
            ("drive_service", f"IV-101-W{width}"),
            ("base_shop", "IV-201"),
            ("bridge_shop", "IV-202"),
            ("sliding_jaw_shop", "IV-203"),
            ("insert_shop", insert),
            ("guide_shop", "IV-205"),
            ("spindle_shop", "IV-206"),
            ("wheel_shop", "IV-207"),
        ]
        pages = dict(
            (id, inspect(folder / "sheets" / (id + ".pdf"), [mark])[0])
            for id, mark in table
        )
        book = inspect(out / (name + "-book.pdf"), [mark for _, mark in table])
        assert list(pages.values()) == book
        assert (
            f"opening {opening:.2f}" in pages["assembly_print"]
            and insert in pages["assembly_print"]
        )
        assert all(
            tag in pages["assembly_print"] and tag in pages["drive_service"]
            for tag in ("SF4X12", "HSP-2-12-A1", "PARTS LIST")
        )
        assert (
            "16.5 FULL FROM 0.75" in pages["sliding_jaw_shop"]
            and "61 FULL FROM 0.5" in pages["spindle_shop"]
        )
        assert f"width {width:.2f}, height {height:.2f}" in pages["insert_shop"]
        assert (
            "28.300" in pages["spindle_shop"]
            and "12.000" in pages["bridge_shop"]
            and "16.00" in pages["wheel_shop"]
        )
        gaps = []
        for id in ["spindle_shop", "sliding_jaw_shop"]:
            with fitz.open(folder / "sheets" / (id + ".pdf")) as doc:
                gaps.append(thread_label_gap(doc[0]))
        assert min(gaps) > 0.15, (name, gaps)
        rows = list(
            csv.DictReader(
                (folder / "bom/inspection_vise.csv").open(encoding="utf-8-sig")
            )
        )
        assert {r["ref"]: int(r["quantity"]) for r in rows} == expected_qty
        for ref, order_no in [
            ("insert_screw", "SF4X12"),
            ("spring_pin", "HSP-2-12-A1"),
        ]:
            row = next(r for r in rows if r["ref"] == ref)
            assert row["part_number"] == order_no and row["source_url"].startswith(
                "https://"
            )
            assert re.search(
                r"\b" + row["quantity"] + r" " + re.escape(order_no) + r"\b",
                pages["assembly_print"],
            )
        capture = json.loads((out / (name + "-service.json")).read_bytes())["capture"]
        view = capture["exploded"]
        wheel = next(
            b for b in view["balloons"] if b["occurrence"] == "drive/handwheel"
        )
        disp = [p - q for p, q in zip(wheel["displayed_mm"], wheel["installed_mm"])]
        assert all(abs(a - b) < 1e-6 for a, b in zip(disp, [36, 0, 0]))
        phase = math.radians(-360 * (opening - 6) / 1.25)
        expected_pin = [0, -40 * math.sin(phase), 40 * math.cos(phase)]
        actual_pin = view["offsets_mm"]["drive/pin"]
        assert all(abs(a - b) < 1e-6 for a, b in zip(actual_pin, expected_pin))
        scene = (folder / "views/inspection_vise.html").read_text(encoding="utf-8")
        assert "drive_service" in scene and "drive/handwheel" in scene
        results.append(
            dict(
                variant=name,
                sheet_count=len(pages),
                book_pages=len(book),
                bill_lines=len(rows),
                installed_items=sum(expected_qty.values()),
                min_thread_label_gap_mm=min(gaps),
                service_balloon_displacement_mm=disp,
                pin_withdrawal_mm=actual_pin,
            )
        )
    revised = inspect(out / "RevisedWide-insert.pdf", ["IV-204-W50-H20"])[0]
    assert "width 50.00, height 20.00" in revised
    (out / "independent-prints.json").write_text(
        json.dumps(results, indent=2), encoding="utf-8"
    )
    print(json.dumps(results, indent=2))


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
