//! Vector PDF representation shared by single sheets and ordered drawing books.
use super::{Mark, Point, Result, Sheet, num};
use std::fmt::{self, Write as _};
use std::io::{self, Cursor, Seek, Write};

const POINTS_PER_MM: f64 = 72. / 25.4;
const FONT: &str =
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>";

pub(super) struct Page {
    pub size: Point,
    stream: String,
}

fn pdf_literal(text: &str) -> Result<String> {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '(' | ')' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            ' '..='~' => out.push(c),
            '\u{00a0}'..='\u{00ff}' => write!(out, "\\{:03o}", c as u32).unwrap(),
            '–' => out.push_str("\\226"),
            '—' => out.push_str("\\227"),
            '’' => out.push_str("\\222"),
            '⌀' => out.push_str("\\330"),
            _ => {
                return Err(format!(
                    "PDF font cannot represent '{c}'. Use SVG for this character."
                ));
            }
        }
    }
    Ok(out)
}

pub(super) fn page(sheet: &Sheet) -> Result<Page> {
    let unit = POINTS_PER_MM;
    let h = sheet.size[1];
    let mut stream = format!("q {} 0 0 {} 0 0 cm\n", num(unit), num(unit));
    for mark in &sheet.marks {
        match mark {
            Mark::Text([x, y], size, text) => writeln!(
                stream,
                "BT /F1 {size} Tf {} {} Td ({}) Tj ET",
                num(*x),
                num(h - y),
                pdf_literal(text)?
            )
            .unwrap(),
            Mark::Triangle(points) => {
                for (i, [x, y]) in points.iter().enumerate() {
                    writeln!(
                        stream,
                        "{} {} {}",
                        num(*x),
                        num(h - y),
                        if i == 0 { "m" } else { "l" }
                    )
                    .unwrap();
                }
                stream.push_str("h f\n");
            }
            Mark::Line(points, width, dash) => {
                writeln!(
                    stream,
                    "{width} w {} 0 d",
                    if *dash { "[2 1]" } else { "[]" }
                )
                .unwrap();
                for (i, [x, y]) in points.iter().enumerate() {
                    writeln!(
                        stream,
                        "{} {} {}",
                        num(*x),
                        num(h - y),
                        if i == 0 { "m" } else { "l" }
                    )
                    .unwrap();
                }
                stream.push_str("S\n");
            }
        }
    }
    stream.push_str("Q\n");
    Ok(Page {
        size: sheet.size,
        stream,
    })
}

// Preserve the established single-page object order. Subsequent pages use
// consecutive page/contents pairs and refer to the same font object (4).
fn page_object(index: usize) -> usize {
    if index == 0 { 3 } else { 4 + 2 * index }
}

fn object(
    out: &mut (impl Write + Seek),
    offsets: &mut Vec<u64>,
    body: fmt::Arguments<'_>,
) -> io::Result<()> {
    offsets.push(out.stream_position()?);
    writeln!(out, "{} 0 obj\n{body}\nendobj", offsets.len())
}

/// Write the page tree once, then each page in turn. Page content stays in
/// memory only until its stream is written. The caller owns atomic publication.
pub(super) fn document(
    out: &mut (impl Write + Seek),
    count: usize,
    pages: impl Iterator<Item = anyhow::Result<Page>>,
) -> anyhow::Result<()> {
    anyhow::ensure!(count > 0, "A drawing book requires at least one drawing");
    let mut offsets = Vec::new();
    writeln!(out, "%PDF-1.4")?;
    object(
        out,
        &mut offsets,
        format_args!("<< /Type /Catalog /Pages 2 0 R >>"),
    )?;
    let kids = (0..count)
        .map(|i| format!("{} 0 R", page_object(i)))
        .collect::<Vec<_>>()
        .join(" ");
    object(
        out,
        &mut offsets,
        format_args!("<< /Type /Pages /Kids [{kids}] /Count {count} >>"),
    )?;
    let mut written = 0;
    for page in pages {
        let Page {
            size: [width, height],
            stream,
        } = page?;
        let contents = if written == 0 {
            5
        } else {
            page_object(written) + 1
        };
        object(
            out,
            &mut offsets,
            format_args!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources << /Font << /F1 4 0 R >> >> /Contents {contents} 0 R >>",
                num(width * POINTS_PER_MM),
                num(height * POINTS_PER_MM)
            ),
        )?;
        if written == 0 {
            object(out, &mut offsets, format_args!("{FONT}"))?;
        }
        object(
            out,
            &mut offsets,
            format_args!("<< /Length {} >>\nstream\n{stream}endstream", stream.len()),
        )?;
        written += 1;
    }
    anyhow::ensure!(written == count, "Drawing page count mismatch");
    let start = out.stream_position()?;
    let size = offsets.len() + 1;
    writeln!(out, "xref\n0 {size}\n0000000000 65535 f ")?;
    for offset in offsets {
        anyhow::ensure!(
            offset < 10_000_000_000,
            "Drawing book exceeds PDF 1.4 offset capacity"
        );
        writeln!(out, "{offset:010} 00000 n ")?;
    }
    writeln!(
        out,
        "trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF"
    )?;
    Ok(())
}

pub(super) fn single(sheet: &Sheet) -> Result<Vec<u8>> {
    let mut output = Cursor::new(Vec::new());
    document(&mut output, 1, std::iter::once(Ok(page(sheet)?))).map_err(|e| e.to_string())?;
    Ok(output.into_inner())
}
