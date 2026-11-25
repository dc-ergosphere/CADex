"""Read and render the issued nine-page rotary-index book independently."""

from pathlib import Path
import json, sys
import fitz
from PIL import Image

out = Path(sys.argv[1])
book = fitz.open(out / "shop-book.pdf")
assert len(book) == 9
pages = []
thumbs = []
for i, page in enumerate(book):
    text = " ".join(page.get_text().split())
    assert (
        "RI-" + str(100 + i) in text
        and len(text) > 260
        and len(page.get_drawings()) > 10
    )
    if i == 0:
        assert "-50 to +45 degrees" in text and "42 mm" in text and "PARTS LIST" in text
    if i == 1:
        assert "X50 Y39" in text and "6.000 to 6.008" in text
    if i == 3:
        assert "6.06 +0.015" in text and "X27 Y0" in text
    w, h = page.rect.width * 25.4 / 72, page.rect.height * 25.4 / 72
    assert abs(w - 420) < 0.5 and abs(h - 297) < 0.5
    spans = [
        s
        for b in page.get_text("dict")["blocks"]
        for line in b.get("lines", [])
        for s in line["spans"]
    ]
    assert all(page.rect.contains(fitz.Rect(s["bbox"])) for s in spans)
    pages.append(
        {
            "number": 100 + i,
            "size_mm": [w, h],
            "paths": len(page.get_drawings()),
            "text_spans": len(spans),
        }
    )
    pix = page.get_pixmap(matrix=fitz.Matrix(0.5, 0.5), alpha=False)
    thumbs.append(Image.frombytes("RGB", (pix.width, pix.height), pix.samples))
w, h = thumbs[0].size
sheet = Image.new("RGB", (3 * w, 3 * h), "white")
for i, im in enumerate(thumbs):
    sheet.paste(im, ((i % 3) * w, (i // 3) * h))
sheet.save(out / "print-review.png")
(out / "independent-print.json").write_text(json.dumps(pages, indent=2) + "\n")
