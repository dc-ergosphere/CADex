use super::Report;
use std::fmt::Write;

fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
fn number(n: f64) -> String {
    if n != 0. && (n.abs() < 1e-6 || n.abs() >= 1e5) {
        format!("{n:.4e}")
    } else {
        format!("{n:.6}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    }
}
pub(super) fn chart(r: &Report) -> String {
    let columns = r.holes.len().min(3);
    let width = (columns * 308 + 28).max(520);
    let height = r.holes.len().div_ceil(columns) * 215 + 112;
    let extent = r
        .holes
        .iter()
        .map(|h| {
            h.radial_deviation_mm
                .unwrap_or(0.)
                .max(h.diametrical_limit_mm / 2.)
        })
        .fold(f64::MIN_POSITIVE, f64::max);
    let coord = |v: f64| (v / extent) * 59.;
    let mut out = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" width="{width}" height="{height}" role="img" aria-label="Hole center deviations in setup coordinates" data-radial-full-scale-mm="{extent}" font-family="Arial, sans-serif" fill="#17252b">
<rect width="100%" height="100%" fill="white"/>"##
    );
    writeln!(
        out,
        r#"<text x="16" y="27" font-size="20">Hole center position | {}</text>"#,
        xml(&r.setup_number)
    )
    .unwrap();
    writeln!(
        out,
        r#"<text x="16" y="49" font-size="13">{} | {}  |  +X right, +Y up. Units mm.</text>"#,
        xml(&r.setup),
        r.coordinates.name()
    )
    .unwrap();
    writeln!(out,r#"<text x="16" y="69" font-size="12">Green ring: allowed radial offset. Center-to-dot vector: observed offset.</text>"#).unwrap();
    for (i, h) in r.holes.iter().enumerate() {
        let x = 12 + (i % columns) * 308;
        let y = 85 + (i / columns) * 215;
        let status = h.status.replace('_', " ");
        let name = xml(&h.target.hole);
        let color = match h.status {
            "in_tolerance" => "#125d83",
            "out_of_tolerance" => "#a13226",
            _ => "#647075",
        };
        writeln!(
            out,
            r##"<g transform="translate({x} {y})" data-hole="{name}">
<rect width="299" height="204" rx="2" fill="white" stroke="#b6c1c3"/>
<text x="12" y="22" font-size="16">{name} | {status}</text>
<path d="M 12 100 H 142 M 77 35 V 165" fill="none" stroke="#bcc8cb"/>
<circle class="zone" cx="77" cy="100" r="{}" fill="none" stroke="#28695a" stroke-width="1.5"/>"##,
            coord(h.diametrical_limit_mm / 2.)
        )
        .unwrap();
        for (j, t) in [
            format!("Nominal X {}", number(h.target.nominal_xy_mm[0])),
            format!("Nominal Y {}", number(h.target.nominal_xy_mm[1])),
            format!("Diameter limit {}", number(h.diametrical_limit_mm)),
        ]
        .iter()
        .enumerate()
        {
            writeln!(
                out,
                r#"<text x="149" y="{}" font-size="12">{t}</text>"#,
                58 + j * 18
            )
            .unwrap()
        }
        if let Some([dx, dy]) = h.offset_xy_mm {
            let (px, py) = (77. + coord(dx), 100. - coord(dy));
            writeln!(out,r#"<line class="observed" x1="77" y1="100" x2="{px}" y2="{py}" stroke="{color}" stroke-width="2.5"/><circle cx="{px}" cy="{py}" r="3.4" fill="{color}"/>"#).unwrap();
            writeln!(out,r#"<text x="149" y="116" font-size="12">dx {}</text><text x="149" y="134" font-size="12">dy {}</text><text x="149" y="155" font-size="12">Position {}</text>"#,number(dx),number(dy),number(h.diametrical_position_mm.unwrap())).unwrap();
        } else {
            out.push_str(r#"<text x="149" y="121" font-size="12">Complete center required</text>"#)
        }
        writeln!(
            out,
            r#"<text x="12" y="190" font-size="11">Shared radial full scale {} mm</text></g>"#,
            number(extent)
        )
        .unwrap();
    }
    let article = r.article.chars().take(40).collect::<String>();
    writeln!(
        out,
        r#"<text x="16" y="{}" font-size="11">{}  |  Source {}  |  Record {}</text>"#,
        height - 12,
        xml(&article),
        &r.source_revision[..12],
        &r.record_sha256[..12]
    )
    .unwrap();
    out.push_str("</svg>\n");
    out
}
