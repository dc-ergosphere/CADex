use super::{Mark, Point, Result, Sheet, approx_width, inset};

// Sheet coordinates use the text baseline and grow downwards. Include Helvetica's
// ascender and descender even for labels containing only numerals.
fn text_box([x, y]: Point, size: f64, text: &str) -> [f64; 4] {
    [
        x,
        y - 1.10 * size,
        x + approx_width(text, size),
        y + 0.32 * size,
    ]
}

fn overlaps(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] <= b[2] && a[1] <= b[3] && a[2] >= b[0] && a[3] >= b[1]
}

fn padded([x, y, u, v]: [f64; 4], d: f64) -> [f64; 4] {
    [x - d, y - d, u + d, v + d]
}

fn obscures(mark: &Mark, area: [f64; 4]) -> bool {
    match mark {
        Mark::Text(p, size, label) => overlaps(text_box(*p, *size, label), area),
        Mark::Line(points, weight, _) => {
            let area = padded(area, weight / 2.);
            points
                .windows(2)
                .any(|p| inset::clip(p[0], p[1], area).is_some())
        }
        Mark::Triangle(points) => {
            // Arrowheads are small. Keep the complete bounding rectangle free.
            let bounds = points.iter().fold(
                [
                    f64::INFINITY,
                    f64::INFINITY,
                    f64::NEG_INFINITY,
                    f64::NEG_INFINITY,
                ],
                |[x, y, u, v], p| [x.min(p[0]), y.min(p[1]), u.max(p[0]), v.max(p[1])],
            );
            overlaps(bounds, area)
        }
    }
}

pub(super) fn place_label(
    sheet: &mut Sheet,
    zone: [f64; 4],
    [min, max]: [f64; 2],
    preferred: f64,
    draw: impl Fn(&mut Sheet, f64),
) -> Result<()> {
    let start = sheet.marks.len();
    let mut attempt = |at: f64| {
        draw(sheet, at);
        let Some(Mark::Text(p, size, label)) = sheet.marks.last() else {
            unreachable!("a linear dimension ends in its measured label")
        };
        let area = padded(text_box(*p, *size, label), 0.35);
        let inside =
            area[0] >= zone[0] && area[2] <= zone[2] && area[1] >= zone[1] && area[3] <= zone[3];
        if inside && !sheet.marks[..start].iter().any(|mark| obscures(mark, area)) {
            return true;
        }
        sheet.marks.truncate(start);
        false
    };
    if attempt(preferred) {
        return Ok(());
    }
    // Try the nearest position first. The view's centre breaks ties in favour
    // of the outside. Include the exact end of a fractional last interval.
    let sign = if preferred >= (min + max) * 0.5 {
        1.
    } else {
        -1.
    };
    for n in 1..=(preferred - min).max(max - preferred).ceil() as usize {
        for offset in [sign * n as f64, -sign * n as f64] {
            let bound = if offset < 0. { min } else { max };
            if n as f64 <= (bound - preferred).abs().ceil()
                && attempt((preferred + offset).clamp(min, max))
            {
                return Ok(());
            }
        }
    }
    Err(
        "dimension text has no clear position in its view; revise the view scale or sheet layout"
            .into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_clear_position_avoids_printed_lines_and_retains_exact_witnesses() {
        let mut sheet = Sheet {
            size: [80., 60.],
            marks: vec![],
            dimension_capture: None,
            inspection: Vec::new(),
        };
        let paint = |s: &mut Sheet, at| s.dimension([20., 10.], [20., 40.], 1, at, "30.00", 80.);
        let line_at = |s: &Sheet| match s.marks.last().unwrap() {
            Mark::Text(p, _, _) => p[0] - 1.,
            _ => unreachable!(),
        };
        place_label(&mut sheet, [0., 0., 80., 60.], [28., 58.], 35., paint).unwrap();
        assert_eq!(line_at(&sheet), 35.);
        sheet.marks.clear();
        sheet.line([37., 10.], [37., 40.], 0.3);
        place_label(&mut sheet, [0., 0., 80., 60.], [28., 58.], 35., paint).unwrap();
        assert_eq!(line_at(&sheet), 37.);
        assert_eq!(sheet.marks.len(), 7);
        assert!(matches!(&sheet.marks[1], Mark::Line(points,_,_) if points[0]==[21.,10.]));
        assert!(matches!(&sheet.marks[6], Mark::Text(_,_,text) if text=="30.00"));
    }

    #[test]
    fn unavailable_space_leaves_the_original_sheet_intact() {
        let mut sheet = Sheet {
            size: [100., 100.],
            marks: vec![],
            dimension_capture: None,
            inspection: Vec::new(),
        };
        sheet.line([0., 25.], [100., 25.], 0.3);
        let error = place_label(
            &mut sheet,
            [0., 0., 100., 100.],
            [40., 45.5],
            42.,
            |s, at| {
                s.dimension([20., 10.], [20., 40.], 1, at, "30.0", 100.);
            },
        )
        .unwrap_err();
        assert!(error.contains("no clear position"));
        assert_eq!(sheet.marks.len(), 1);
    }
}
