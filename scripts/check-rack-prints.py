"""Compare issued PDF text/vector pages and BOMs with independent gear dimensions."""

import csv
import json
import math
from pathlib import Path
import sys

import fitz


def page_text(page):
    assert len(page.get_drawings()) > 20
    for word in page.get_text("words"):
        assert page.rect.contains(fitz.Rect(word[:4])), word
    return " ".join(page.get_text().split())


def main(root):
    results = []
    sheets = [
        "installation",
        "base_shop",
        "rack_shop",
        "pinion_shop",
        "post_shop",
        "pin_shop",
        "fence_shop",
    ]
    for sub, m in [("Nominal", 1.25), ("Revised", 1.5)]:
        directory = root / sub
        with fitz.open(directory / "book.pdf") as book:
            assert len(book) == 7
            pages = {}
            for i, name in enumerate(sheets):
                with fitz.open(directory / "shop/sheets" / (name + ".pdf")) as doc:
                    assert len(doc) == 1
                    pages[name] = page_text(doc[0])
                    assert pages[name] == page_text(book[i])
                    assert f"Sheet {i+1}/7" in pages[name]
        pitch = math.pi * m
        half = (pitch - 0.16) / 4
        rack = pages["rack_shop"]
        for phrase in [
            f"18 teeth, module {m}",
            "pressure angle 20.00 degrees",
            f"Linear pitch {pitch:.4f}",
            f"tooth thickness {2*half:.4f}",
            "backlash setting 0.1600",
            f"First tooth centre {pitch/2:.4f}",
            f"addendum {m:.4f}",
            f"dedendum {1.25*m:.4f}",
            f"root radius {.24*m:.4f}",
            f"{18*pitch:.4f}",
            f"RC-202-M{m}",
            "DETAIL B 8:1",
            "40.00 from the rear",
        ]:
            assert phrase in rack, (phrase, rack)
        pinion = pages["pinion_shop"]
        for phrase in [
            f"20 teeth, module {m}",
            f"Pitch dia {20*m:.3f}",
            f"base dia {20*m*math.cos(math.radians(20)):.3f}",
            f"Circular tooth thickness {2*half:.4f}",
            "Face clock mark",
            f"RC-203-M{m}",
        ]:
            assert phrase in pinion, (phrase, pinion)
        assembly = pages["installation"]
        assert f"{20*m*math.pi:.2f} mm per turn" in assembly
        assert (
            "2 SF4X12" in assembly
            and f"RC-202-M{m}" in assembly
            and f"RC-203-M{m}" in assembly
        )
        with (directory / "shop/bom/rack_carriage.csv").open(encoding="utf-8-sig") as f:
            rows = list(csv.DictReader(f))
        assert len(rows) == 7 and sum(int(r["quantity"]) for r in rows) == 8
        screw = next(r for r in rows if r["ref"] == "insert_screw")
        assert screw["part_number"] == "SF4X12" and int(screw["quantity"]) == 2
        results.append(
            dict(
                size=sub,
                module_mm=m,
                pitch_line_pitch_mm=pitch,
                reference_tooth_thickness_mm=2 * half,
                printed_rack_mark=f"RC-202-M{m}",
                printed_pinion_mark=f"RC-203-M{m}",
                individual_pages=7,
                book_pages=7,
                complete_bom_items=8,
                enlarged_tooth_detail="DETAIL B" in rack,
            )
        )
    (root / "independent-prints.json").write_text(
        json.dumps(results, indent=2), encoding="utf-8"
    )
    print(json.dumps(results, indent=2))


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
