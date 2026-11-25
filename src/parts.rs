//! Parametric feature compilation. Lengths are in millimetres, angles in degrees.
use crate::kernel::Shape;
use anyhow::{Context, Result, bail, ensure};
use cadrum::{DVec2, DVec3, Edge, Solid};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashSet};

struct Expression<'a> {
    text: &'a str,
    params: &'a Value,
}

impl Expression<'_> {
    fn next(&mut self) -> Option<u8> {
        self.text = self.text.trim_start();
        self.text.as_bytes().first().copied()
    }

    fn call(&mut self, name: &str, depth: usize) -> Result<f64> {
        self.text = &self.text[1..];
        let mut args = Vec::new();
        if self.next() != Some(b')') {
            loop {
                args.push(self.evaluate(0, depth + 1)?);
                if self.next() != Some(b',') {
                    break;
                }
                self.text = &self.text[1..];
            }
        }
        ensure!(
            self.next() == Some(b')'),
            "missing closing parenthesis after {name}"
        );
        self.text = &self.text[1..];
        match (name, args.as_slice()) {
            ("sin" | "cos" | "tan", [degrees]) => {
                let angle = degrees.rem_euclid(360.);
                let (s, c) = match angle {
                    0. => (0., 1.),
                    90. => (1., 0.),
                    180. => (0., -1.),
                    270. => (-1., 0.),
                    _ => angle.to_radians().sin_cos(),
                };
                Ok(match name {
                    "sin" => s,
                    "cos" => c,
                    _ => {
                        ensure!(c != 0., "tan is undefined at an odd multiple of 90 degrees");
                        s / c
                    }
                })
            }
            ("asin" | "acos", [x]) => {
                ensure!(
                    (-1. ..=1.).contains(x),
                    "{name} needs an argument from -1 to 1"
                );
                Ok(if name == "asin" { x.asin() } else { x.acos() }.to_degrees())
            }
            ("atan", [x]) => Ok(x.atan().to_degrees()),
            ("atan2", [y, x]) => {
                ensure!(*y != 0. || *x != 0., "atan2 needs a nonzero direction");
                Ok(y.atan2(*x).to_degrees())
            }
            ("sqrt", [x]) => {
                ensure!(*x >= 0., "sqrt needs a nonnegative argument");
                Ok(x.sqrt())
            }
            ("abs", [x]) => Ok(x.abs()),
            ("min" | "max", [_, _, ..]) => Ok(args
                .into_iter()
                .reduce(if name == "min" { f64::min } else { f64::max })
                .unwrap()),
            _ => bail!("unknown function or wrong argument count for {name}"),
        }
    }

    fn evaluate(&mut self, precedence: u8, depth: usize) -> Result<f64> {
        ensure!(depth < 64, "expression nesting exceeds 64");
        let mut lhs = match self.next().context("missing operand")? {
            b'(' => {
                self.text = &self.text[1..];
                let n = self.evaluate(0, depth + 1)?;
                ensure!(self.next() == Some(b')'), "missing closing parenthesis");
                self.text = &self.text[1..];
                n
            }
            sign @ (b'-' | b'+') => {
                self.text = &self.text[1..];
                let n = self.evaluate(3, depth + 1)?;
                if sign == b'-' { -n } else { n }
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                let len = self
                    .text
                    .bytes()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == b'_')
                    .count();
                let (name, rest) = self.text.split_at(len);
                self.text = rest;
                if self.next() == Some(b'(') {
                    self.call(name, depth)?
                } else {
                    self.params[name]
                        .as_f64()
                        .with_context(|| format!("unknown numeric parameter {name}"))?
                }
            }
            b'0'..=b'9' | b'.' => {
                let mut len = self
                    .text
                    .bytes()
                    .take_while(|c| c.is_ascii_digit() || *c == b'.')
                    .count();
                let bytes = self.text.as_bytes();
                if matches!(bytes.get(len), Some(b'e' | b'E')) {
                    len += 1;
                    if matches!(bytes.get(len), Some(b'+' | b'-')) {
                        len += 1
                    }
                    len += bytes[len..]
                        .iter()
                        .take_while(|c| c.is_ascii_digit())
                        .count();
                }
                let (token, rest) = self.text.split_at(len);
                self.text = rest;
                token.parse::<f64>().context("invalid number")?
            }
            _ => bail!("invalid arithmetic operand"),
        };
        while let Some(op) = self.next() {
            let rank = match op {
                b'+' | b'-' => 1,
                b'*' | b'/' => 2,
                _ => break,
            };
            if rank < precedence {
                break;
            }
            self.text = &self.text[1..];
            let rhs = self.evaluate(rank + 1, depth + 1)?;
            lhs = match op {
                b'+' => lhs + rhs,
                b'-' => lhs - rhs,
                b'*' => lhs * rhs,
                _ => lhs / rhs,
            };
            ensure!(lhs.is_finite(), "non-finite arithmetic result");
        }
        ensure!(lhs.is_finite(), "expected a finite number");
        Ok(lhs)
    }
}

pub fn value(expr: &Value, params: &Value) -> Result<f64> {
    if let Some(n) = expr.as_f64() {
        return Ok(n);
    }
    let text = expr.as_str().context("expected a number or expression")?;
    ensure!(text.len() <= 1024, "expression exceeds 1024 bytes");
    let mut parser = Expression { text, params };
    let n = parser.evaluate(0, 0)?;
    ensure!(
        parser.next().is_none(),
        "unexpected expression suffix {:?}",
        parser.text
    );
    Ok(n)
}

/// OCCT models with an absolute geometric confusion tolerance of 1e-7 mm.
/// Above the point where adjacent f64 coordinates are farther apart than that,
/// a translation can collapse distinct endpoints before the kernel sees them.
pub(crate) fn geometric_value(expr: &Value, params: &Value) -> Result<f64> {
    geometric_number(value(expr, params)?)
}

pub(crate) fn geometric_number(n: f64) -> Result<f64> {
    let size = n.abs();
    ensure!(
        size.is_finite() && size.next_up() - size <= 1e-7,
        "coordinate or dimension {n} exceeds 1e-7 mm floating-point resolution"
    );
    Ok(n)
}

pub(crate) fn coords<const N: usize>(expr: &Value, params: &Value) -> Result<[f64; N]> {
    let seq = expr.as_array().context("expected coordinates")?;
    ensure!(seq.len() == N, "expected {N} coordinates");
    let mut out = [0.; N];
    for (dst, src) in out.iter_mut().zip(seq) {
        *dst = geometric_value(src, params)?;
    }
    Ok(out)
}

pub fn evaluate_datums(spec: &Value) -> Result<Value> {
    Ok(resolve_part_datums(spec, None)?.0)
}

pub(crate) fn resolve_part_datums(spec: &Value, solid: Option<&Solid>) -> Result<(Value, Value)> {
    let mut datums = json!({});
    let mut selections = json!({});
    let mut brep: Option<Vec<u8>> = None;
    if let Some(frames) = spec.get("datums") {
        for (name, frame) in frames.as_object().context("datums must be an object")? {
            if frame.get("kind").is_some() {
                if brep.is_none() {
                    brep = Some(crate::integrity::brep(
                        solid.context("Geometric datums require the constructed part solid")?,
                    )?);
                }
                let (resolved, evidence) =
                    crate::geometric_datums::resolve(brep.as_deref().unwrap(), frame)
                        .with_context(|| format!("datum {name}"))?;
                datums[name] = resolved;
                selections[name] = evidence;
                continue;
            }
            let mut result = json!({});
            for (field, vector) in frame.as_object().context("expected datum frame")? {
                ensure!(
                    matches!(field.as_str(), "origin" | "x" | "z"),
                    "unknown datum field {field}"
                );
                result[field] = json!(coords::<3>(vector, &spec["parameters"])?);
            }
            datums[name] = result;
        }
    }
    Ok((datums, selections))
}

#[path = "parts/profiles.rs"]
mod profiles;
#[path = "parts/sketch.rs"]
mod sketch;
pub use sketch::solve_sketch;

struct Feature<'a> {
    fields: &'a Value,
    params: &'a Value,
    op: &'a str,
    links: &'a BTreeMap<&'a str, &'a Shape>,
}

impl Feature<'_> {
    fn n(&self, field: &str) -> Result<f64> {
        geometric_value(&self.fields[field], self.params).with_context(|| field.to_owned())
    }
    fn positive(&self, field: &str) -> Result<f64> {
        let n = self.n(field)?;
        ensure!(n > 1e-7, "{field} must exceed the kernel tolerance of 1e-7");
        Ok(n)
    }
    fn vec(&self, field: &str, default: DVec3) -> Result<DVec3> {
        self.fields
            .get(field)
            .map(|v| coords(v, self.params).map(DVec3::from_array))
            .unwrap_or(Ok(default))
    }
    fn axis(&self) -> Result<DVec3> {
        self.vec("axis", DVec3::Z)?
            .try_normalize()
            .context("axis must have a direction")
    }
    fn points(&self, field: &str) -> Result<&Vec<Value>> {
        let pts = self.fields[field]
            .as_array()
            .with_context(|| format!("{field} must be a list"))?;
        ensure!(!pts.is_empty(), "{field} must contain at least one item");
        Ok(pts)
    }
    fn check_fields(&self) -> Result<()> {
        let extra = crate::design_tree::feature_fields(self.op)
            .with_context(|| format!("unknown operation {:?}", self.op))?;
        for key in self
            .fields
            .as_object()
            .context("expected feature object")?
            .keys()
        {
            ensure!(
                matches!(key.as_str(), "op" | "id") || extra.contains(key),
                "unknown {} field {key}",
                self.op
            );
        }
        Ok(())
    }
    fn primitive(&self) -> Result<Solid> {
        let origin = self.vec("origin", DVec3::ZERO)?;
        match self.op {
            "linked_solid" => placed_link(self.fields, self.params, self.links),
            "spur_gear" => crate::gears::build(self.fields, self.params),
            "spur_rack" => crate::gears::rack::build(self.fields, self.params),
            "helical_thread" => self.helical_thread(origin),
            "bent_strip" | "flanged_tray" => crate::sheet_metal::folded(self.fields, self.params),
            "box" => {
                let size = DVec3::from_array(coords(&self.fields["size"], self.params)?);
                ensure!(size.min_element() > 1e-7, "box dimensions must be positive");
                let end = origin + size;
                for coordinate in end.to_array() {
                    geometric_number(coordinate)?;
                }
                ensure!(
                    (end - origin).min_element() > 1e-7,
                    "box endpoints coincide within kernel tolerance"
                );
                Ok(Solid::cube(origin, end))
            }
            "cylinder" => Ok(Solid::cylinder(
                self.positive("diameter")? / 2.,
                self.axis()? * self.positive("length")?,
            )
            .translate(origin)),
            "sphere" => Ok(Solid::sphere(self.positive("diameter")? / 2.).translate(origin)),
            "cone" => {
                let (a, b) = (self.n("base_diameter")? / 2., self.n("end_diameter")? / 2.);
                Ok(cone(a, b, self.axis()?, self.positive("length")?)?.translate(origin))
            }
            "extrude" => {
                let frame = profiles::Frame::parse(self.fields, self.params)?;
                let length = self.n("length")?;
                ensure!(length.abs() > 1e-7, "extrusion length must be nonzero");
                Ok(Solid::extrude(
                    &profiles::profile(&self.fields["profile"], &frame, self.params)?,
                    frame.u.cross(frame.v) * length,
                )?)
            }
            "revolve" => {
                let angle = value(self.fields.get("angle").unwrap_or(&json!(360)), self.params)?;
                ensure!(angle > 0. && angle <= 360., "angle must be in (0,360]");
                Ok(Solid::revolve(
                    &profiles::profile(
                        &self.fields["profile"],
                        &profiles::Frame {
                            origin,
                            u: DVec3::X,
                            v: DVec3::Z,
                        },
                        self.params,
                    )?,
                    origin,
                    DVec3::Z,
                    angle.to_radians(),
                )?)
            }
            "sweep" => profiles::sweep(self.fields, self.params),
            "loft" => profiles::loft(self.fields, self.params),
            _ => bail!("unknown primitive {}", self.op),
        }
    }
    fn helical_thread(&self, origin: DVec3) -> Result<Solid> {
        let major = self.positive("major_diameter")?;
        let minor = self.positive("minor_diameter")?;
        let pitch = self.positive("pitch")?;
        let length = self.positive("length")?;
        let crest = self.positive("crest_width")?;
        let root = self.positive("root_width")?;
        ensure!(
            major - minor > 2e-7,
            "major_diameter must exceed minor_diameter"
        );
        ensure!(
            pitch - crest - root > 2e-7,
            "two thread flanks must fit between the crest and root flats"
        );
        let left = match self.fields.get("hand") {
            None => false,
            Some(v) if v == "right" => false,
            Some(v) if v == "left" => true,
            _ => bail!("hand must be right or left"),
        };
        let axis = self.axis()?;
        let reference = match self.fields.get("phase_direction") {
            Some(v) => {
                let radial = DVec3::from_array(coords(v, self.params)?)
                    .try_normalize()
                    .context("phase_direction must have a direction")?;
                ensure!(
                    axis.dot(radial).abs() < 1e-8,
                    "phase_direction must be perpendicular to axis"
                );
                radial
            }
            None if axis.x.abs() > 0.99 => DVec3::Y,
            None => DVec3::X,
        };
        let tangent = axis.cross(reference).normalize();
        let radial = tangent.cross(axis);
        let phase = self
            .fields
            .get("phase_deg")
            .map(|v| value(v, self.params))
            .transpose()?
            .unwrap_or(0.)
            .rem_euclid(360.)
            .to_radians();
        let (sin, cos) = phase.sin_cos();
        let radial = radial * cos + tangent * sin;
        let orientation =
            cadrum::DQuat::from_mat3(&cadrum::DMat3::from_cols(radial, axis.cross(radial), axis))
                .normalize();
        let mut tool =
            crate::kernel::helical_thread(major / 2., minor / 2., pitch, length, crest, root)?;
        if left {
            tool = tool.mirror(DVec3::ZERO, DVec3::Y);
        }
        if let Some((direction, angle)) = crate::kernel::axis_angle(orientation.to_array()) {
            tool = tool.rotate(DVec3::ZERO, DVec3::from_array(direction), angle);
        }
        Ok(tool.translate(origin))
    }
    fn drill(&self, mut stock: Solid, placement: &Placement) -> Result<Solid> {
        let axis = placement.direction(self.axis()?);
        let radius = self.positive("diameter")? / 2.;
        let blind = match self.fields.get("depth") {
            None => None,
            Some(v) if v.as_str() == Some("through") => None,
            Some(_) => Some(self.positive("depth")?),
        };
        let [min, max] = if blind.is_some() {
            crate::integrity::optimal_bounds(&stock)?
        } else {
            stock.bounding_box()
        };
        let recess = self.recess(radius, blind, axis)?;
        let mid = (min + max) * 0.5;
        let half = (max - min).dot(axis.abs()) * 0.5 + 1.;
        let far_corner = DVec3::select(axis.cmpge(DVec3::ZERO), max, min);
        for (i, p) in self.points("centers")?.iter().enumerate() {
            let c = placement.point(DVec3::from_array(coords(p, self.params)?));
            let (start, height) = match blind {
                // If the specified bottom already reaches the far side of the
                // entire stock, the remaining cutter is in free space. Moving
                // its cap off a tangent exit avoids a spurious STEP trim.
                Some(h) if h >= (far_corner - c).dot(axis) => (c, h + 1.),
                Some(h) => (c, h),
                None => (c + axis * ((mid - c).dot(axis) - half), half * 2.),
            };
            let tool = Solid::cylinder(radius, axis * height).translate(start);
            stock = combine(stock, &tool, Mode::Cut).with_context(|| format!("hole center {i}"))?;
            if let Some(recess) = &recess {
                stock = combine(stock, &recess.clone().translate(c), Mode::Cut)
                    .with_context(|| format!("recess at hole center {i}"))?;
            }
        }
        Ok(stock)
    }
    fn recess(&self, pilot: f64, blind: Option<f64>, axis: DVec3) -> Result<Option<Solid>> {
        let (key, f) = match (
            self.fields.get("counterbore"),
            self.fields.get("countersink"),
        ) {
            (None, None) => return Ok(None),
            (Some(f), None) => ("counterbore", f),
            (None, Some(f)) => ("countersink", f),
            _ => bail!("specify one recess per hole"),
        };
        let extra = if key == "counterbore" {
            "depth"
        } else {
            "angle"
        };
        for field in f.as_object().context("recess must be an object")?.keys() {
            ensure!(
                field == "diameter" || field == extra,
                "unexpected {key} field {field}"
            );
        }
        let r = geometric_value(&f["diameter"], self.params)? * 0.5;
        ensure!(
            r > pilot + 1e-7,
            "recess diameter must exceed pilot diameter"
        );
        let depth = if key == "counterbore" {
            geometric_value(&f["depth"], self.params)?
        } else {
            let angle = value(&f["angle"], self.params)?;
            ensure!(
                angle > 0. && angle < 180.,
                "countersink included angle must lie between 0 and 180 degrees"
            );
            (r - pilot) / (angle * 0.5).to_radians().tan()
        };
        ensure!(depth.is_finite() && depth > 1e-7, "invalid recess depth");
        if let Some(blind) = blind {
            ensure!(
                blind >= depth,
                "pilot depth is shallower than recess bottom"
            );
        }
        let solid = if key == "counterbore" {
            Solid::cylinder(r, axis * depth)
        } else {
            cone(r, pilot, axis, depth)?
        };
        Ok(Some(solid))
    }
    fn shell(&self, stock: Solid) -> Result<Solid> {
        let t = self.n("thickness")?;
        ensure!(t.abs() > 1e-7, "shell thickness must be nonzero");
        let mut faces = Vec::new();
        let mut ids = HashSet::new();
        if let Some(open) = self.fields.get("open_faces_at") {
            for p in open.as_array().context("open_faces_at must be an array")? {
                let point = DVec3::from_array(coords(p, self.params)?);
                let mut found = stock
                    .iter_face()
                    .filter(|f| f.project(point).0.distance(point) <= 1e-6);
                let face = found.next().with_context(|| format!("no face at {p}"))?;
                ensure!(found.next().is_none(), "ambiguous face at {p}");
                ensure!(ids.insert(face.id()), "duplicate face selector");
                faces.push(face);
            }
        }
        Ok(stock.shell(t, faces)?)
    }
    fn pattern(&self, mut stock: Solid, previous: &[Value]) -> Result<Solid> {
        let source = self.fields["source"]
            .as_str()
            .context("pattern needs a source feature id")?;
        let source = previous
            .iter()
            .find(|f| f["id"] == source)
            .with_context(|| format!("unknown preceding feature {source}"))?;
        let source = Feature {
            fields: source,
            params: self.params,
            op: source["op"].as_str().context("source operation missing")?,
            links: self.links,
        };
        ensure!(
            matches!(
                source.op,
                "box"
                    | "linked_solid"
                    | "spur_gear"
                    | "spur_rack"
                    | "helical_thread"
                    | "cylinder"
                    | "cone"
                    | "sphere"
                    | "extrude"
                    | "revolve"
                    | "loft"
                    | "sweep"
                    | "holes"
            ),
            "source must be a primitive, profile feature or hole group"
        );
        let count = if self.op == "mirror" {
            2.
        } else {
            self.n("count")?
        };
        ensure!(
            count.fract() == 0. && (2. ..=4096.).contains(&count),
            "pattern count must be an integer between 2 and 4096 including the original"
        );
        let tool = if source.op == "holes" {
            None
        } else {
            Some(source.primitive()?)
        };
        let origin = self.vec("origin", DVec3::ZERO)?;
        let placement = match self.op {
            "mirror" => Placement::Mirror(
                origin,
                self.vec("normal", DVec3::ZERO)?
                    .try_normalize()
                    .context("mirror needs a nonzero normal")?,
            ),
            "linear_pattern" => Placement::Shift(self.vec("step", DVec3::ZERO)?),
            _ => Placement::Turn(
                origin,
                self.axis()?,
                self.fields
                    .get("angle_step")
                    .map(|e| value(e, self.params))
                    .transpose()?
                    .unwrap_or(360. / count)
                    .to_radians(),
            ),
        };
        for i in 1..count as u32 {
            let place = placement.multiple(i as f64);
            stock = match &tool {
                Some(tool) => combine(
                    stock,
                    &place.solid(tool.clone()),
                    Mode::read(source.fields)?,
                ),
                None => source.drill(stock, &place),
            }
            .with_context(|| format!("copy {} of {}", i + 1, count))?;
        }
        Ok(stock)
    }
    fn finish(&self, stock: Solid) -> Result<Solid> {
        let mut edges = Vec::new();
        let mut ids = HashSet::new();
        for raw in self.points("edges_at")? {
            let point = DVec3::from_array(coords(raw, self.params)?);
            let found: Vec<_> = stock
                .iter_edge()
                .filter(|e| e.project(point).0.distance(point) <= 1e-6)
                .collect();
            ensure!(
                found.len() == 1,
                "edge selector {raw} matched {} edges",
                found.len()
            );
            ensure!(ids.insert(found[0].id()), "duplicate edge selector");
            edges.push(found[0]);
        }
        if self.op == "fillet" {
            Ok(stock.fillet_edges(self.positive("radius")?, edges)?)
        } else {
            Ok(stock.chamfer_edges(self.positive("distance")?, edges)?)
        }
    }
    fn apply(&self, stock: Option<Solid>, previous: &[Value]) -> Result<Solid> {
        self.check_fields()?;
        match self.op {
            "bent_tube" => {
                ensure!(
                    stock.is_none(),
                    "bent_tube must start a part as its stock blank"
                );
                crate::tube_routing::build(self.fields, self.params)
            }
            "tube_member" => {
                ensure!(
                    stock.is_none(),
                    "tube_member must start a part as its stock blank"
                );
                crate::fabrication::tube_member(self.fields, self.params)
            }
            "holes" => self.drill(
                stock.context("holes require stock")?,
                &Placement::Shift(DVec3::ZERO),
            ),
            "shell" => self.shell(stock.context("shell requires stock")?),
            "linear_pattern" | "circular_pattern" | "mirror" => {
                self.pattern(stock.context("pattern requires stock")?, previous)
            }
            "fillet" | "chamfer" => self.finish(stock.context("edge finish requires stock")?),
            _ => {
                let mode = Mode::read(self.fields)?;
                let tool = self.primitive()?;
                match stock {
                    Some(s) => combine(s, &tool, mode),
                    None if !matches!(mode, Mode::Add) => {
                        bail!("subtraction or intersection requires stock")
                    }
                    None => Ok(tool),
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Placement {
    Shift(DVec3),
    Turn(DVec3, DVec3, f64),
    Mirror(DVec3, DVec3),
}

impl Placement {
    fn multiple(self, count: f64) -> Self {
        match self {
            Self::Shift(v) => Self::Shift(v * count),
            Self::Turn(o, axis, a) => Self::Turn(o, axis, a * count),
            other => other,
        }
    }
    fn direction(&self, v: DVec3) -> DVec3 {
        match *self {
            Self::Shift(_) => v,
            Self::Mirror(_, n) => v - 2. * v.dot(n) * n,
            Self::Turn(_, axis, a) => cadrum::DQuat::from_axis_angle(axis, a) * v,
        }
    }
    fn point(&self, p: DVec3) -> DVec3 {
        match *self {
            Self::Shift(v) => p + v,
            Self::Mirror(o, _) | Self::Turn(o, _, _) => o + self.direction(p - o),
        }
    }
    fn solid(&self, s: Solid) -> Solid {
        match *self {
            Self::Shift(v) => s.translate(v),
            Self::Mirror(o, n) => s.mirror(o, n),
            Self::Turn(o, axis, a) => s.rotate(o, axis, a),
        }
    }
}

fn validate_polygon(points: &[DVec2]) -> Result<()> {
    ensure!(
        (3..=4096).contains(&points.len()),
        "profile requires 3 to 4096 vertices"
    );
    let edges: Vec<_> = points
        .iter()
        .copied()
        .zip(points.iter().copied().cycle().skip(1))
        .collect();
    let mut area2 = 0.;
    for (i, &(a, b)) in edges.iter().enumerate() {
        ensure!(a.distance(b) > 1e-7, "zero length profile edge {i}");
        area2 += (a - points[0]).perp_dot(b - points[0]);
        for (j, &(c, d)) in edges.iter().enumerate().skip(i + 2) {
            if i == 0 && j == edges.len() - 1 {
                continue;
            }
            if b.max(a).cmplt(c.min(d)).any() || d.max(c).cmplt(a.min(b)).any() {
                continue;
            }
            let ab = b - a;
            let cd = d - c;
            ensure!(
                ab.perp_dot(c - a) * ab.perp_dot(d - a) > 0.
                    || cd.perp_dot(a - c) * cd.perp_dot(b - c) > 0.,
                "profile edges {i} and {j} intersect"
            );
        }
    }
    ensure!(area2.abs() > 1e-14, "profile encloses zero area");
    Ok(())
}

#[derive(Clone, Copy)]
enum Mode {
    Add,
    Cut,
    Intersect,
}

/// Revolve a meridian through the fallible OCCT builder. The infallible
/// primitive binding can terminate the process for a near-degenerate tip.
fn cone(base: f64, top: f64, axis: DVec3, height: f64) -> Result<Solid> {
    geometric_number(height)?;
    ensure!(height > 1e-7, "cone height is below kernel tolerance");
    ensure!(
        [base, top].into_iter().all(|r| r == 0. || r > 1e-7) && (base - top).abs() > 1e-7,
        "cone radii must be distinct and each must be zero or exceed kernel tolerance"
    );
    let radial = axis.any_orthonormal_vector();
    let end = axis * height;
    let mut vertices = vec![DVec3::ZERO];
    if base > 0. {
        vertices.push(radial * base);
    }
    if top > 0. {
        vertices.push(end + radial * top);
    }
    vertices.push(end);
    let edges = vertices
        .iter()
        .zip(vertices.iter().cycle().skip(1))
        .map(|(&a, &b)| Edge::line(a, b))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Solid::revolve(
        &edges,
        DVec3::ZERO,
        axis,
        std::f64::consts::TAU,
    )?)
}
impl Mode {
    fn read(f: &Value) -> Result<Self> {
        match f.get("mode") {
            None => Ok(Self::Add),
            Some(v) if v == "add" => Ok(Self::Add),
            Some(v) if v == "cut" => Ok(Self::Cut),
            Some(v) if v == "intersect" => Ok(Self::Intersect),
            _ => bail!("mode must be add, cut or intersect"),
        }
    }
}

fn combine(stock: Solid, tool: &Solid, mode: Mode) -> Result<Solid> {
    let initial = stock.volume();
    let out = match mode {
        Mode::Cut => (&stock - tool).build()?,
        Mode::Add => (&stock + tool).build()?,
        Mode::Intersect => (&stock * tool).build()?,
    };
    let delta = if matches!(mode, Mode::Add) {
        out.volume() - initial
    } else {
        initial - out.volume()
    };
    ensure!(
        delta > initial.abs() * f64::EPSILON * 8.,
        "operation makes no measurable material change"
    );
    Ok(out)
}

pub fn build_part(spec: &Value) -> Result<Solid> {
    build_part_from_base(spec, None)
}

pub fn build_part_from_base(spec: &Value, base: Option<Solid>) -> Result<Solid> {
    build_part_with_links(spec, base, &BTreeMap::new())
}

/// Collect definition-space part dependencies for project-level rebuild ordering.
pub fn references(spec: &Value) -> Result<BTreeSet<&str>> {
    let mut refs = BTreeSet::new();
    if let Some(source) = spec.get("source") {
        let fields = source
            .as_object()
            .context("part source must be an object")?;
        let allowed: &[&str] = if source.get("ref").is_some() {
            refs.insert(
                source["ref"]
                    .as_str()
                    .context("derived source needs a part ref")?,
            );
            &["ref", "rotation", "translation"]
        } else {
            ensure!(
                source["step_asset"].is_string() && source["solid_index"].is_u64(),
                "source needs ref or STEP asset and solid index"
            );
            &["step_asset", "solid_index"]
        };
        for k in fields.keys() {
            ensure!(
                allowed.contains(&k.as_str()),
                "unexpected part source field {k}"
            );
        }
    }
    if let Some(features) = spec.get("features") {
        for feature in features.as_array().context("features must be a list")? {
            if feature["op"] == "linked_solid" {
                refs.insert(feature["ref"].as_str().with_context(|| {
                    format!("feature {} needs a linked part ref", feature["id"])
                })?);
            }
        }
    }
    Ok(refs)
}

fn placed_link(f: &Value, params: &Value, links: &BTreeMap<&str, &Shape>) -> Result<Solid> {
    let reference = f["ref"].as_str().context("missing linked part ref")?;
    let def = links
        .get(reference)
        .with_context(|| format!("unresolved linked part {reference}"))?;
    ensure!(
        def.0.len() == 1,
        "linked tool {reference} must be a single part"
    );
    if f.get("rotation").is_none() && f.get("translation").is_none() {
        return Ok(def.0[0].clone());
    }
    let shift = f
        .get("translation")
        .map(|v| coords(v, params).map(DVec3::from_array))
        .transpose()?
        .unwrap_or_default();
    let turn = if let Some(rot) = f.get("rotation") {
        let fields = rot.as_object().context("rotation needs axis and degrees")?;
        ensure!(
            fields
                .keys()
                .all(|k| matches!(k.as_str(), "axis" | "degrees")),
            "unknown rotation field"
        );
        let axis = DVec3::from_array(coords(&rot["axis"], params)?)
            .try_normalize()
            .context("rotation axis has no direction")?;
        let angle = value(&rot["degrees"], params)?
            .rem_euclid(360.)
            .to_radians();
        cadrum::DQuat::from_axis_angle(axis, angle)
    } else {
        cadrum::DQuat::IDENTITY
    };
    let m = cadrum::DMat4::from_rotation_translation(turn, shift)
        .transpose()
        .to_cols_array();
    Ok(def.transformed(m).map_err(anyhow::Error::msg)?.0.remove(0))
}

/// Rebuild from a supplied imported base or a referenced master in the given part library.
pub fn build_part_with_links(
    spec: &Value,
    imported: Option<Solid>,
    links: &BTreeMap<&str, &Shape>,
) -> Result<Solid> {
    let name = spec["id"].as_str().context("part needs an id")?;
    references(spec)?;
    let base = match spec.get("source") {
        Some(source) if source.get("ref").is_some() => {
            ensure!(
                imported.is_none(),
                "part cannot have both a linked and an imported base"
            );
            Some(placed_link(source, &spec["parameters"], links)?)
        }
        Some(_) => Some(imported.context("STEP base was not supplied")?),
        None => imported,
    };
    if let Some(s) = &base {
        crate::integrity::validate(s)
            .with_context(|| format!("{name}: linked or imported base"))?;
    }
    let params = &spec["parameters"];
    if let Some(params) = spec.get("parameters") {
        for (name, v) in params.as_object().context("expected parameter map")? {
            let mut bytes = name.bytes();
            ensure!(
                matches!(bytes.next(), Some(b'a'..=b'z' | b'A'..=b'Z' | b'_'))
                    && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_'),
                "invalid parameter name {name:?}"
            );
            ensure!(v.is_number(), "parameter {name} must be numeric");
        }
    }
    let features = match spec.get("features") {
        Some(f) => f.as_array().context("features must be a list")?.as_slice(),
        None if base.is_some() => &[],
        None => bail!("features must be a list"),
    };
    let mut ids = HashSet::new();
    let mut stock = base;
    for (index, f) in features.iter().enumerate() {
        let id = f["id"]
            .as_str()
            .with_context(|| format!("{name}: feature {index} missing id"))?;
        ensure!(
            !id.trim().is_empty() && ids.insert(id),
            "{name}: empty or duplicate feature id {id:?}"
        );
        let op = f["op"]
            .as_str()
            .with_context(|| format!("{name}.{id}: missing op"))?;
        let feature = Feature {
            fields: f,
            params,
            op,
            links,
        };
        let shape = feature
            .apply(stock, &features[..index])
            .with_context(|| format!("{name}.{id} ({op})"))?;
        crate::integrity::validate(&shape)
            .with_context(|| format!("{name}.{id}: invalid feature result"))?;
        stock = Some(shape);
    }
    stock.context("empty part feature list")
}
