use super::{coords, geometric_value, validate_polygon};
use anyhow::{Context, Result, bail, ensure};
use cadrum::{BSplineEnd, DVec2, DVec3, Edge, Face, ProfileOrient, Solid, Surface, SurfaceKind};
use serde_json::Value;

fn keys(input: &Value, allowed: &[&str]) -> Result<()> {
    for key in input.as_object().context("expected object")?.keys() {
        ensure!(allowed.contains(&key.as_str()), "unexpected field {key}");
    }
    Ok(())
}

pub(super) struct Frame {
    pub origin: DVec3,
    pub u: DVec3,
    pub v: DVec3,
}

impl Frame {
    pub fn parse(input: &Value, params: &Value) -> Result<Self> {
        let origin = input
            .get("origin")
            .map(|c| coords(c, params).map(DVec3::from_array))
            .transpose()?
            .unwrap_or(DVec3::ZERO);
        let (u, v) = match input.get("plane") {
            None => (DVec3::X, DVec3::Y),
            Some(p) if p == "XY" => (DVec3::X, DVec3::Y),
            Some(p) if p == "XZ" => (DVec3::X, DVec3::Z),
            Some(p) if p == "YZ" => (DVec3::Y, DVec3::Z),
            Some(p) if p.is_object() => {
                keys(p, &["x", "y"])?;
                let u = DVec3::from_array(coords(&p["x"], params)?)
                    .try_normalize()
                    .context("zero sketch x direction")?;
                let v = DVec3::from_array(coords(&p["y"], params)?)
                    .try_normalize()
                    .context("zero sketch y direction")?;
                ensure!(u.dot(v).abs() <= 1e-9, "sketch axes must be perpendicular");
                (u, v)
            }
            _ => bail!("expected sketch plane XY/XZ/YZ or {{x,y}}"),
        };
        Ok(Self { origin, u, v })
    }
    fn point(&self, p: DVec2) -> DVec3 {
        self.origin + self.u * p.x + self.v * p.y
    }
}

/// Construct a contiguous chain with exact end-to-end connectivity.
/// Both planar sketch contours and spatial sweep spines share this syntax.
fn chain(
    input: &Value,
    map: impl Fn(&Value) -> Result<DVec3>,
    closed: bool,
    reverse: bool,
) -> Result<Vec<Edge>> {
    keys(input, &["start", "segments"])?;
    let first = map(&input["start"])?;
    let mut start = first;
    let mut edges = Vec::new();
    for seg in input["segments"]
        .as_array()
        .context("missing segment list")?
    {
        keys(seg, &["to", "via", "spline"])?;
        let end = map(&seg["to"])?;
        ensure!(
            end.distance(start) > 1e-7,
            "segment has identical endpoints"
        );
        let (a, b) = if reverse { (end, start) } else { (start, end) };
        let edge = match (seg.get("via"), seg.get("spline")) {
            (Some(mid), None) => Edge::arc_3pts(a, map(mid)?, b)?,
            (None, Some(raw)) => {
                let mut points = vec![start];
                for p in raw.as_array().context("spline needs intermediate points")? {
                    points.push(map(p)?);
                }
                points.push(end);
                if reverse {
                    points.reverse();
                }
                Edge::bspline(&points, BSplineEnd::NotAKnot)?
            }
            (None, None) => Edge::line(a, b)?,
            _ => bail!("a segment cannot specify both via and spline"),
        };
        edges.push(edge);
        start = end;
    }
    ensure!(!edges.is_empty(), "empty path");
    if closed && start.distance(first) > 1e-7 {
        edges.push(if reverse {
            Edge::line(first, start)?
        } else {
            Edge::line(start, first)?
        });
    }
    if reverse {
        edges.reverse();
    }
    Ok(edges)
}

fn solve_profile_sketch(raw: &Value, sketch: &Value, params: &Value) -> Result<Value> {
    let result = super::solve_sketch(sketch, params)?;
    let allow = raw
        .get("allow_underconstrained")
        .map(|v| {
            v.as_bool()
                .context("allow_underconstrained must be boolean")
        })
        .transpose()?
        .unwrap_or(false);
    ensure!(
        result["status"] == "fully_constrained" || allow && result["status"] == "underconstrained",
        "sketch {}, {} local degrees of freedom, residuals {}",
        result["status"],
        result["dof"],
        result["constraint_residuals"]
    );
    Ok(result)
}

fn named_loop(solved: &Value, name: &str) -> Result<Value> {
    let names = solved["loops"]
        .get(name)
        .and_then(Value::as_array)
        .with_context(|| format!("unknown named curve loop {name}"))?;
    let mut start = None;
    let mut segments = Vec::new();
    for entry in names {
        let curve = &solved["curves"][entry.as_str().context("expected curve name")?];
        let coord = |key: &str| -> Result<&Value> {
            Ok(&solved["points"][curve[key].as_str().context("missing curve endpoint")?])
        };
        if start.is_none() {
            start = Some(coord("from")?);
        }
        let mut segment = serde_json::json!({"to":coord("to")?});
        if let Some(mid) = curve.get("midpoint") {
            segment["via"] = mid.clone();
        }
        segments.push(segment);
    }
    Ok(serde_json::json!({"start":start.context("empty named loop")?,"segments":segments}))
}

fn contour(raw: &Value, frame: &Frame, params: &Value, reverse: bool) -> Result<Vec<Edge>> {
    let uv = |p: &Value| coords(p, params).map(DVec2::from_array);
    if let Some(sketch) = raw.get("sketch") {
        keys(raw, &["sketch", "loop", "allow_underconstrained"])?;
        let result = solve_profile_sketch(raw, sketch, params)?;
        if let Some(name) = raw["loop"].as_str() {
            return contour(&named_loop(&result, name)?, frame, params, reverse);
        }
        let mut points = Vec::new();
        for point in raw["loop"]
            .as_array()
            .context("sketch loop must name ordered vertices")?
        {
            let name = point.as_str().context("expected loop point name")?;
            points.push(
                result["points"]
                    .get(name)
                    .with_context(|| format!("unknown loop point {name}"))?
                    .clone(),
            );
        }
        return contour(&Value::Array(points), frame, params, reverse);
    }
    if let Some(poly) = raw.as_array() {
        let mut pts = poly.iter().map(uv).collect::<Result<Vec<_>>>()?;
        if pts.len() > 1 && pts.first() == pts.last() {
            pts.pop();
        }
        validate_polygon(&pts)?;
        if reverse {
            pts.reverse();
        }
        let world: Vec<_> = pts.into_iter().map(|p| frame.point(p)).collect();
        return Ok(Edge::polygon(&world)?);
    }
    if let Some(d) = raw.get("diameter") {
        keys(raw, &["diameter", "center"])?;
        let diameter = geometric_value(d, params)?;
        ensure!(diameter > 2e-7, "circle diameter must exceed 2e-7");
        let c = raw
            .get("center")
            .map(uv)
            .transpose()?
            .unwrap_or(DVec2::ZERO);
        return Ok(vec![
            Edge::circle(
                diameter / 2.,
                if reverse {
                    frame.v.cross(frame.u)
                } else {
                    frame.u.cross(frame.v)
                },
            )?
            .translate(frame.point(c)),
        ]);
    }
    chain(raw, |p| uv(p).map(|p| frame.point(p)), true, reverse)
}

fn surface(frame: &Frame, hole: bool) -> Surface {
    let normal = frame.u.cross(frame.v);
    Surface {
        origin: frame.origin,
        axis_x: frame.u,
        axis_z: if hole { -normal } else { normal },
        kind: SurfaceKind::Plane,
    }
}

/// Face construction checks the exact trimmed curves with OCCT's BRepCheck_Analyzer.
/// A closed contour can arrive in either winding. For holes its face normal points
/// opposite the outer loop so those edges subtract area when assembled together.
fn checked_contour(
    raw: &Value,
    frame: &Frame,
    params: &Value,
    hole: bool,
) -> Result<(Vec<Edge>, f64)> {
    let plane = surface(frame, hole);
    let mut edges = contour(raw, frame, params, false)?;
    let face = match Face::face(&plane, &edges) {
        Ok(f) => f,
        Err(_) => {
            edges = contour(raw, frame, params, true)?;
            Face::face(&plane, &edges)
                .context("sketch contour is self-intersecting or has zero area")?
        }
    };
    Ok((edges, face.area()))
}

pub fn profile(raw: &Value, frame: &Frame, params: &Value) -> Result<Vec<Edge>> {
    if let (Some(sketch), Some(holes)) = (raw.get("sketch"), raw.get("holes")) {
        keys(raw, &["sketch", "loop", "holes", "allow_underconstrained"])?;
        let solved = solve_profile_sketch(raw, sketch, params)?;
        let get_loop =
            |v: &Value| named_loop(&solved, v.as_str().context("expected named curve loop")?);
        let outer = get_loop(&raw["loop"])?;
        let holes = holes
            .as_array()
            .context("holes must be a list of named loops")?
            .iter()
            .map(get_loop)
            .collect::<Result<Vec<_>>>()?;
        return profile(
            &serde_json::json!({"outer":outer,"holes":holes}),
            frame,
            params,
        );
    }
    if let Some(outer) = raw.get("outer") {
        keys(raw, &["outer", "holes"])?;
        let (mut edges, mut area) = checked_contour(outer, frame, params, false)?;
        if let Some(holes) = raw.get("holes") {
            for hole in holes
                .as_array()
                .context("holes must be a list of contours")?
            {
                let (inner, a) = checked_contour(hole, frame, params, true)?;
                area -= a;
                edges.extend(inner);
            }
        }
        let whole = Face::face(&surface(frame, false), &edges)
            .context("profile holes cross, touch or escape their boundary")?;
        ensure!(
            area > 0. && (whole.area() - area).abs() <= 1e-8 * area + 1e-10,
            "profile loops failed area consistency check"
        );
        Ok(edges)
    } else {
        Ok(checked_contour(raw, frame, params, false)?.0)
    }
}

pub fn loft(f: &Value, params: &Value) -> Result<Solid> {
    let mut sections = Vec::new();
    for section in f["sections"].as_array().context("loft requires sections")? {
        keys(section, &["profile", "origin", "plane"])?;
        let frame = Frame::parse(section, params)?;
        sections.push(checked_contour(&section["profile"], &frame, params, false)?.0);
    }
    ensure!(sections.len() >= 2, "loft needs at least two sections");
    let ruled = f
        .get("ruled")
        .map(|v| v.as_bool().context("ruled must be boolean"))
        .transpose()?
        .unwrap_or(false);
    Ok(Solid::loft(&sections, ruled)?)
}

pub fn sweep(f: &Value, params: &Value) -> Result<Solid> {
    let frame = Frame::parse(f, params)?;
    let wire = checked_contour(&f["profile"], &frame, params, false)?.0;
    let spine = chain(
        &f["path"],
        |p| coords(p, params).map(DVec3::from_array),
        false,
        false,
    )?;
    let orient = match f.get("orientation") {
        None => ProfileOrient::Torsion,
        Some(v) if v == "torsion" => ProfileOrient::Torsion,
        Some(v) if v == "fixed" => ProfileOrient::Fixed,
        Some(v) if v.is_array() => ProfileOrient::Up(
            DVec3::from_array(coords(v, params)?)
                .try_normalize()
                .context("zero sweep up direction")?,
        ),
        _ => bail!("orientation must be torsion, fixed or an up direction"),
    };
    Ok(Solid::sweep(&wire, &spine, orient)?)
}
