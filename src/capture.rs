//! Orthographic PNG capture for agents. The browser and native renderer use
//! the same placed geometry, B-rep edge curves, Z-up views and part palette.
use crate::{
    project::Model,
    section::{MaterialRegion, PrincipalCut},
    viewer::{scene_at, section_scene},
};
use anyhow::{Context, Result, ensure};
use clap::ValueEnum;
use glam::{DVec2, DVec3};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
};

#[derive(Clone, Copy, ValueEnum, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum View {
    Iso,
    Top,
    Front,
    Right,
    Back,
    Left,
    Bottom,
}
#[derive(Clone, Copy, PartialEq, ValueEnum, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Shaded,
    Edges,
    Wireframe,
}
pub struct Options {
    pub view: View,
    pub mode: Mode,
    pub width: u32,
    pub height: u32,
    pub occurrence: Option<String>,
}
const BACKGROUND: [u8; 3] = [26, 32, 38];
const PALETTE: [[u8; 3]; 6] = [
    [168, 186, 194],
    [118, 166, 166],
    [198, 171, 132],
    [142, 163, 190],
    [175, 151, 172],
    [158, 177, 148],
];

struct Frame {
    right: DVec3,
    up: DVec3,
    eye: DVec3,
}
impl Frame {
    fn new(view: View) -> Self {
        let (eye, right) = match view {
            View::Iso => (
                DVec3::new(1., -1., 1.).normalize(),
                DVec3::new(1., 1., 0.).normalize(),
            ),
            View::Top => (DVec3::Z, DVec3::X),
            View::Bottom => (-DVec3::Z, DVec3::X),
            View::Front => (-DVec3::Y, DVec3::X),
            View::Back => (DVec3::Y, -DVec3::X),
            View::Right => (DVec3::X, DVec3::Y),
            View::Left => (-DVec3::X, -DVec3::Y),
        };
        Self {
            right,
            up: eye.cross(right),
            eye,
        }
    }
    fn project(&self, p: DVec3) -> DVec3 {
        DVec3::new(self.right.dot(p), -self.up.dot(p), self.eye.dot(p))
    }
}
struct Raster {
    width: usize,
    height: usize,
    pixels: Vec<[u8; 3]>,
    depth: Vec<f64>,
}

/// At each row of pixel centres retain the sorted crossings of the material
/// boundary. Even/odd spans preserve holes and the uncut portions of a shelf.
struct MaterialMask(Vec<Vec<f64>>);
impl MaterialMask {
    fn new(regions: &[MaterialRegion], height: usize, project: impl Fn([f64; 3]) -> DVec3) -> Self {
        let mut rows = vec![Vec::new(); height];
        for ring in regions.iter().flat_map(|r| &r.rings) {
            let points: Vec<_> = ring.iter().map(|p| project(p.to_array())).collect();
            for (a, b) in points.iter().zip(points.iter().cycle().skip(1)) {
                let (lower, upper) = if a.y <= b.y { (a, b) } else { (b, a) };
                let y0 = ((lower.y - 0.5).ceil() as usize).min(height);
                let y1 = ((upper.y - 0.5).ceil() as usize).min(height);
                for (i, row) in rows[y0..y1].iter_mut().enumerate() {
                    let y = (y0 + i) as f64 + 0.5;
                    row.push(lower.x + (upper.x - lower.x) * ((y - lower.y) / (upper.y - lower.y)));
                }
            }
        }
        for row in &mut rows {
            row.sort_by(f64::total_cmp);
        }
        Self(rows)
    }
    fn contains(&self, x: usize, y: usize) -> bool {
        self.0[y].partition_point(|&edge| edge <= x as f64 + 0.5) % 2 == 1
    }
}

impl Raster {
    fn mark(&mut self, p: DVec2, radius: f64, color: [u8; 3]) {
        let low = (p - DVec2::splat(radius)).floor().max(DVec2::ZERO);
        let high = (p + DVec2::splat(radius)).ceil();
        for y in low.y as usize..(high.y as usize).min(self.height) {
            for x in low.x as usize..(high.x as usize).min(self.width) {
                if (DVec2::new(x as f64 + 0.5, y as f64 + 0.5) - p).length_squared()
                    <= radius * radius
                {
                    self.pixels[y * self.width + x] = color;
                }
            }
        }
    }

    fn balloon(&mut self, anchor: DVec2, label: DVec2, item: usize, sample: f64) {
        // Overlay positions and digit sizes are specified in output pixels.
        let accent = [255, 221, 161];
        let (a, b) = (anchor * sample, label * sample);
        let length = a.distance(b).ceil() as usize;
        for i in 0..=length {
            self.mark(
                a.lerp(b, i as f64 / length.max(1) as f64),
                0.85 * sample,
                accent,
            );
        }
        self.mark(a, 1.8 * sample, accent);
        let text = item.to_string();
        let radius = (6. + 4. * text.len() as f64).max(11.);
        self.mark(b, radius * sample, accent);
        self.mark(b, (radius - 1.5) * sample, [32, 42, 50]);
        const DIGITS: [[u8; 5]; 10] = [
            [7, 5, 5, 5, 7],
            [2, 6, 2, 2, 7],
            [7, 1, 7, 4, 7],
            [7, 1, 7, 1, 7],
            [5, 5, 7, 1, 1],
            [7, 4, 7, 1, 7],
            [7, 4, 7, 5, 7],
            [7, 1, 1, 1, 1],
            [7, 5, 7, 5, 7],
            [7, 5, 7, 1, 7],
        ];
        for (i, c) in text.bytes().enumerate() {
            for (row, &bits) in DIGITS[(c - b'0') as usize].iter().enumerate() {
                for col in 0..3 {
                    if bits & (4 >> col) != 0 {
                        let x = (4 * i + col) as f64 * 2. - (4 * text.len() - 2) as f64;
                        self.mark(
                            b + DVec2::new(x, 2. * row as f64 - 4.) * sample,
                            1.25 * sample,
                            [255; 3],
                        );
                    }
                }
            }
        }
    }
    fn triangle(
        &mut self,
        points: [DVec3; 3],
        lights: [f64; 3],
        tint: [u8; 3],
        shaded: bool,
        material: Option<&MaterialMask>,
    ) {
        let [a, b, c] = points;
        let ab = (b - a).truncate();
        let ac = (c - a).truncate();
        let area = ab.perp_dot(ac);
        if area.abs() < 1e-10 {
            return;
        }
        let lo = a.min(b).min(c).floor().max(DVec3::ZERO);
        let hi = a.max(b).max(c).ceil();
        let accent = [225., 155., 94.];
        let cut_color =
            std::array::from_fn(|i| (0.42 * f64::from(tint[i]) + 0.58 * accent[i]).round() as u8);
        for y in lo.y as usize..=(hi.y as usize).min(self.height - 1) {
            for x in lo.x as usize..=(hi.x as usize).min(self.width - 1) {
                let delta = DVec2::new(x as f64 + 0.5, y as f64 + 0.5) - a.truncate();
                let u = delta.perp_dot(ac) / area;
                let v = ab.perp_dot(delta) / area;
                let w = 1. - u - v;
                if u < -1e-9 || v < -1e-9 || w < -1e-9 {
                    continue;
                }
                let z = w * a.z + u * b.z + v * c.z;
                let i = y * self.width + x;
                if z <= self.depth[i] {
                    continue;
                }
                self.depth[i] = z;
                if shaded {
                    let light = w * lights[0] + u * lights[1] + v * lights[2];
                    self.pixels[i] = if material.is_some_and(|mask| mask.contains(x, y)) {
                        cut_color
                    } else {
                        tint.map(|n| (f64::from(n) * light).round().clamp(0., 255.) as u8)
                    };
                }
            }
        }
    }
    fn edge(&mut self, a: DVec3, b: DVec3, bias: f64, mode: Mode, line_width: usize) {
        let delta = b - a;
        let steps = delta.x.abs().max(delta.y.abs()).ceil().max(1.) as usize;
        for step in 0..=steps {
            let p = a + delta * (step as f64 / steps as f64);
            let x = p.x.floor() as isize;
            let y = p.y.floor() as isize;
            for offset_y in 0..line_width as isize {
                for offset_x in 0..line_width as isize {
                    let (x, y) = (x + offset_x, y + offset_y);
                    if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
                        continue;
                    }
                    let i = y as usize * self.width + x as usize;
                    if p.z + bias >= self.depth[i] {
                        self.pixels[i] = if mode == Mode::Wireframe {
                            [187, 209, 215]
                        } else {
                            [45, 57, 63]
                        };
                    } else if mode == Mode::Wireframe && self.pixels[i] == BACKGROUND {
                        self.pixels[i] = [86, 106, 115];
                    }
                }
            }
        }
    }
    fn rgb(&self, sample: usize) -> Vec<u8> {
        let mut rgb = Vec::with_capacity(self.width * self.height * 3 / (sample * sample));
        for y in (0..self.height).step_by(sample) {
            for x in (0..self.width).step_by(sample) {
                let mut sum = [0usize; 3];
                for j in 0..sample {
                    for i in 0..sample {
                        for (channel, value) in sum
                            .iter_mut()
                            .zip(self.pixels[(y + j) * self.width + x + i])
                        {
                            *channel += usize::from(value);
                        }
                    }
                }
                rgb.extend(sum.map(|c| ((c + sample * sample / 2) / (sample * sample)) as u8));
            }
        }
        rgb
    }
}

pub fn write(model: &Model, id: &str, options: &Options, writer: impl Write) -> Result<Value> {
    write_with_section(model, id, options, None, writer)
}

pub fn write_with_section(
    model: &Model,
    id: &str,
    options: &Options,
    cut: Option<PrincipalCut>,
    writer: impl Write,
) -> Result<Value> {
    write_presentation(model, id, options, cut, None, writer)
}
pub fn write_presentation(
    model: &Model,
    id: &str,
    options: &Options,
    cut: Option<PrincipalCut>,
    preset: Option<(&crate::exploded::Preset, f64)>,
    writer: impl Write,
) -> Result<Value> {
    let mut offsets = BTreeMap::new();
    if let Some((p, percentage)) = preset {
        ensure!(
            (0.0..=100.0).contains(&percentage),
            "Separation must be 0 to 100 percent"
        );
        for (path, delta) in &p.layout.offsets {
            offsets.insert(path.clone(), delta.map(|x| x * (percentage / 100.0)));
        }
    }
    let Options {
        width,
        height,
        view,
        mode,
        ..
    } = *options;
    ensure!(
        (64..=4096).contains(&width)
            && (64..=4096).contains(&height)
            && u64::from(width) * u64::from(height) <= 4_194_304,
        "Capture dimensions must be 64 to 4096 pixels per side and at most 4194304 pixels total"
    );
    let visible = |path: &str| {
        options.occurrence.as_deref().is_none_or(|selected| {
            path == selected
                || path
                    .strip_prefix(selected)
                    .is_some_and(|suffix| suffix.starts_with('/'))
        })
    };
    let (scene, caps) = match cut {
        Some(cut) => section_scene(model, id, cut, &offsets, visible)?,
        None => (scene_at(model, id, &offsets)?, Default::default()),
    };
    let mut parts = BTreeMap::new();
    if let Ok(leaves) = model.leaves(id) {
        for leaf in leaves {
            let next = parts.len();
            parts.entry(leaf.reference.as_str()).or_insert(next);
        }
    }
    let colors = scene
        .faces
        .iter()
        .map(|f| {
            let next = parts.len();
            let color = *parts.entry(f.part.as_str()).or_insert(next);
            visible(&f.occurrence).then_some(PALETTE[color % PALETTE.len()])
        })
        .collect::<Vec<_>>();
    let paths: BTreeSet<_> = scene
        .faces
        .iter()
        .filter(|f| visible(&f.occurrence))
        .map(|f| f.occurrence.as_str())
        .collect();
    ensure!(!paths.is_empty(), "No occurrence matches the selected path");
    let frame = Frame::new(view);
    let origin = DVec3::from_array(*scene.vertices.first().context("Empty model")?);
    let project = |p: [f64; 3]| frame.project(DVec3::from_array(p) - origin);
    let mut vertices = scene
        .vertices
        .iter()
        .copied()
        .map(project)
        .collect::<Vec<_>>();
    let mut lo = DVec3::splat(f64::INFINITY);
    let mut hi = -lo;
    let mut triangles = 0;
    for (triangle, &face) in scene.indices.chunks_exact(3).zip(&scene.face_indices) {
        if colors[face].is_none() {
            continue;
        }
        triangles += 1;
        for &i in triangle {
            lo = lo.min(vertices[i]);
            hi = hi.max(vertices[i]);
        }
    }
    ensure!(triangles > 0, "Model has no visible triangles");
    let sample = if width * height <= 1_048_576 { 2 } else { 1 };
    let (w, h) = (width as usize * sample, height as usize * sample);
    let scale =
        0.85 * (w as f64 / (hi.x - lo.x).max(1e-12)).min(h as f64 / (hi.y - lo.y).max(1e-12));
    let center = (lo + hi) * 0.5;
    let screen = |p: DVec3| {
        DVec3::new(
            (p.x - center.x) * scale + w as f64 * 0.5,
            (p.y - center.y) * scale + h as f64 * 0.5,
            p.z,
        )
    };
    for p in &mut vertices {
        *p = screen(*p);
    }
    let key = DVec3::new(-0.45, -0.72, 0.72).normalize();
    let fill = DVec3::new(0.8, -0.25, 0.35).normalize();
    let lights = scene
        .normals
        .iter()
        .map(|n| {
            let n = frame.project(DVec3::from_array(*n));
            0.42 + 0.53 * n.dot(key).max(0.) + 0.24 * n.dot(fill).max(0.)
        })
        .collect::<Vec<_>>();
    let mut raster = Raster {
        width: w,
        height: h,
        pixels: vec![BACKGROUND; w * h],
        depth: vec![f64::NEG_INFINITY; w * h],
    };
    let masks: Vec<_> = caps
        .bodies
        .iter()
        .map(|(_, regions)| MaterialMask::new(regions, h, |p| screen(project(p))))
        .collect();
    for (t, &face) in scene.indices.chunks_exact(3).zip(&scene.face_indices) {
        if let Some(color) = colors[face] {
            let indices = [t[0], t[1], t[2]];
            raster.triangle(
                indices.map(|i| vertices[i]),
                indices.map(|i| lights[i]),
                color,
                mode != Mode::Wireframe,
                caps.face_body.get(&face).map(|&i| &masks[i]),
            );
        }
    }
    if mode != Mode::Shaded {
        for edge in scene.edges.iter().filter(|e| visible(&e.occurrence)) {
            for pair in edge.points.windows(2) {
                raster.edge(
                    screen(project(pair[0])),
                    screen(project(pair[1])),
                    1.5 / scale + 0.025,
                    mode,
                    sample,
                );
            }
        }
    }
    let mut balloons = Vec::new();
    if let Some((preset, _)) = preset {
        let mut placed = Vec::<(DVec2, f64)>::new();
        for b in preset
            .layout
            .balloons
            .iter()
            .filter(|b| paths.contains(b.path.as_str()))
        {
            let installed = DVec3::from(b.installed_mm);
            let delta = DVec3::from(offsets.get(&b.path).copied().unwrap_or_default());
            let displayed = installed + delta;
            if cut.is_some_and(|c| {
                (if c.side() == "higher" { -1. } else { 1. }) * (displayed[c.axis] - c.at) > 1e-7
            }) {
                continue;
            }
            let anchor = screen(project(displayed.to_array())).truncate() / sample as f64;
            let pad = (6. + 4. * b.item.to_string().len() as f64).max(11.) + 3.;
            let border = DVec2::splat(pad);
            let limit = DVec2::new(f64::from(width), f64::from(height)) - border;
            let mut label = (anchor + 2. * DVec2::from_array(b.offset_mm)).clamp(border, limit);
            for _ in 0..=placed.len() {
                if placed
                    .iter()
                    .all(|(p, r)| p.distance(label) >= *r + pad - 3.)
                {
                    break;
                }
                label.y = if label.y + 2. * pad <= limit.y {
                    label.y + 2. * pad
                } else {
                    border.y
                };
            }
            raster.balloon(anchor, label, b.item, sample as f64);
            placed.push((label, pad));
            balloons.push(json!({"item":b.item,"occurrence":b.path,"part":b.part,"ordered_ref":b.reference,
                "face_index":b.face_index,"installed_mm":b.installed_mm,"displayed_mm":displayed.to_array(),
                "anchor_px":anchor.to_array(),"label_px":label.to_array()}));
        }
    }
    let mut encoder = png::Encoder::new(writer, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut png = encoder.write_header()?;
    png.write_image_data(&raster.rgb(sample))?;
    png.finish()?;
    let mut report = json!({"width":width,"height":height,"view":view,"mode":mode,"triangles":triangles,"occurrences":paths,"projection":"orthographic"});
    if let Some((preset, percentage)) = preset {
        report["exploded"] = json!({"drawing":preset.drawing,"number":preset.number,"scope":preset.scope,
            "separation_percent":percentage,"offsets_mm":offsets,"display_bounds_mm":scene.bounds,"balloons":balloons});
    }
    if let Some(cut) = cut {
        let mut areas = BTreeMap::<&str, f64>::new();
        let mut regions_count = 0;
        for (path, regions) in &caps.bodies {
            *areas.entry(path).or_default() += regions.iter().map(|r| r.area).sum::<f64>();
            regions_count += regions.len();
        }
        report["section"] = json!({"axis":cut.axis_name(),"position_mm":cut.at,"keep":cut.side(),
            "cut_area_by_occurrence_mm2":areas,"cut_faces":regions_count});
    }
    Ok(report)
}
