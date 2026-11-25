"""Inspect the four issued drawing pages with PyMuPDF and render them for shop review."""

import json
from pathlib import Path
import sys
import fitz
from PIL import Image

out = Path(sys.argv[1])
report = []
for pitch in (72, 96):
    folder = out / ("pitch" + str(pitch))
    book = fitz.open(folder / "shop-book.pdf")
    assert len(book) == 2
    images = []
    for index, page in enumerate(book):
        text = " ".join(page.get_text().split())
        assert (
            str(pitch) in text
            and "LK-" + str(101 + index) in text
            and len(page.get_drawings()) >= 10
        )
        required = (
            [
                "two tangent straight lands",
                "R14.00",
                "R10.00",
                f"X{pitch:.2f}",
                f"X{pitch/3:.2f}",
                f"X{2*pitch/3:.2f}",
            ]
            if index == 0
            else [
                "12.000 to 12.018",
                "8.000 to 8.015",
                f"{pitch:.2f} +/-0.025",
                "6.00 +0.05 / +0.00",
            ]
        )
        for expectation in required:
            assert expectation in text, (pitch, index, expectation, text)
        w, h = (page.rect.width * 25.4 / 72, page.rect.height * 25.4 / 72)
        assert abs(w - 420) < 0.5 and abs(h - 297) < 0.5
        spans = [
            s
            for b in page.get_text("dict")["blocks"]
            for line in b.get("lines", [])
            for s in line["spans"]
        ]
        assert all(page.rect.contains(fitz.Rect(s["bbox"])) for s in spans)
        report.append(
            {
                "pitch_mm": pitch,
                "sheet": index + 1,
                "page_mm": [w, h],
                "verified_text": required,
                "vector_path_count": len(page.get_drawings()),
                "text_spans": len(spans),
            }
        )
        pix = page.get_pixmap(matrix=fitz.Matrix(0.7, 0.7), alpha=False)
        images.append(Image.frombytes("RGB", (pix.width, pix.height), pix.samples))
    montage = Image.new(
        "RGB", (images[0].width, sum(im.height for im in images)), (255, 255, 255)
    )
    offset = 0
    for im in images:
        montage.paste(im, (0, offset))
        offset += im.height
    montage.save(folder / "print-review.png")
(out / "independent-print.json").write_text(json.dumps(report, indent=2) + "\n")
