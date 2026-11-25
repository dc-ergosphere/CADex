"""Read every issued vector drawing, check A3 stock and produce a visual contact sheet."""

import json
import sys
from pathlib import Path
import fitz
from PIL import Image

root = Path(sys.argv[1])
records = []
for variant in ("baseline", "revised", "indexed"):
    folder = root / variant
    book = fitz.open(folder / "shop-book.pdf")
    assert len(book) == 6
    thumbnails = []
    for i, p in enumerate(book):
        w, h = p.rect.width * 25.4 / 72, p.rect.height * 25.4 / 72
        assert abs(w - 420) < 0.5 and abs(h - 297) < 0.5
        text = p.get_text()
        assert (
            "TP-" + str(100 + i) in text
            and len(text) > 280
            and len(p.get_drawings()) > 10
        )
        normalized = " ".join(text.split())
        revised = variant != "baseline"
        diameter = 10 if revised else 8
        od = 14 if revised else 12
        height = 12 if revised else 10
        table = 18 if revised else 14
        required = [
            ["PARTS LIST", "head diameter 10 max", "180 degrees"],
            ["X +/-54, Y +/-34", "50.00 +/-0.015", f"{table:.2f} FRONT"],
            [
                f"Two thru seats diameter {od:.2f} +0.008",
                "(-12,-10), (8,10) and (18,-10)",
            ],
            [f"Turn locating land diameter {diameter:.2f}", "6.012 to 6.016"],
            [f"Opposing flats at X +/-{diameter/2-.30:.2f}", "6.012 to 6.016"],
            [
                f"Turn OD {od:.2f} +0.016 / +0.012 and length {height:.2f}",
                f"Finish bore diameter {diameter+.04:.2f}",
            ],
        ]
        for phrase in required[i]:
            assert phrase in normalized, (variant, i, phrase, normalized)

        spans = [
            s
            for b in p.get_text("dict")["blocks"]
            if "lines" in b
            for l in b["lines"]
            for s in l["spans"]
        ]
        assert all(p.rect.contains(fitz.Rect(s["bbox"])) for s in spans)
        records.append(
            {
                "variant": variant,
                "sheet": 100 + i,
                "page_mm": [round(w, 2), round(h, 2)],
                "text_spans": len(spans),
                "drawing_paths": len(p.get_drawings()),
            }
        )
        pix = p.get_pixmap(matrix=fitz.Matrix(0.53, 0.53), alpha=False)
        im = Image.frombytes("RGB", [pix.width, pix.height], pix.samples)
        thumbnails.append(im)
    w, h = thumbnails[0].size
    contact = Image.new("RGB", (w * 2, h * 3), (255, 255, 255))
    for i, im in enumerate(thumbnails):
        contact.paste(im, ((i % 2) * w, (i // 2) * h))
    contact.save(folder / "print-contact.png")
(root / "independent-pdf.json").write_text(json.dumps(records, indent=2) + "\n")
