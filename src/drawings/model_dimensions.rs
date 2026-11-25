//! Preserve the validated paper geometry of authored dimensions in the subject's
//! model coordinate system. These witnesses lie on a drawing projection plane.
use super::{Mark, Point, Section, Sheet, View, approx_width};
use crate::viewer_dimensions::LocalDimension;

pub(super) struct DimensionCapture {
    bounds: [f64; 6],
    section: Option<(&'static str, f64)>,
    pub dimensions: Vec<LocalDimension>,
}

impl DimensionCapture {
    pub fn new(bounds: [f64; 6], section: Option<&Section>) -> Self {
        Self {
            bounds,
            section: section.map(|s| (s.view(), s.at)),
            dimensions: vec![],
        }
    }
}

impl Sheet {
    pub(super) fn record_dimension(
        &mut self,
        view: &View,
        start: usize,
        kind: &'static str,
        value: f64,
        anchors: &[Point],
    ) {
        let Some(capture) = &mut self.dimension_capture else {
            return;
        };
        let (u, v, n, sign, outer) = match view.projection {
            "top" => (0, 1, 2, 1., capture.bounds[5]),
            "front" => (0, 2, 1, -1., capture.bounds[1]),
            "right" => (1, 2, 0, 1., capture.bounds[3]),
            _ => unreachable!("validated orthographic projection"),
        };
        let cut = capture.section.filter(|(name, _)| *name == view.name);
        let depth = cut.map_or(outer, |(_, at)| at);
        let position = |p: Point| {
            let mut xyz = [0.; 3];
            xyz[u] = view.model_center[0] + (p[0] - view.paper_center[0]) / view.scale;
            xyz[v] = view.model_center[1] - (p[1] - view.paper_center[1]) / view.scale;
            xyz[n] = depth;
            xyz
        };
        let mut lines = vec![];
        let mut text = None;
        for mark in &self.marks[start..] {
            match mark {
                Mark::Line(polyline, _, _) => {
                    lines.push(polyline.iter().copied().map(position).collect())
                }
                Mark::Triangle([a, b, c]) => {
                    lines.push([*a, *b, *c, *a].into_iter().map(position).collect())
                }
                Mark::Text(p, size, label) => {
                    text = Some((
                        label,
                        position([p[0] + approx_width(label, *size) / 2., p[1] - size * 0.4]),
                    ))
                }
            }
        }
        let (label, label_point) = text.expect("a completed drawing dimension has a label");
        let mut origin = [0.; 3];
        origin[n] = depth;
        let mut normal = [0.; 3];
        normal[n] = sign;
        let measure = LocalDimension {
            kind,
            value,
            label: label.clone(),
            view: view.name,
            projection: view.projection,
            plane: if cut.is_some() {
                "section"
            } else {
                "projection"
            },
            origin,
            normal,
            anchors: anchors.iter().copied().map(position).collect(),
            lines,
            label_point,
        };
        if !capture.dimensions.contains(&measure) {
            capture.dimensions.push(measure);
        }
    }
}
