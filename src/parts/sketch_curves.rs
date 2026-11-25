//! Directed, named planar curves defined on the sketch's existing point variables.
use super::{Rule, point};
use crate::parts::{geometric_number, geometric_value};
use anyhow::{Context, Result, bail, ensure};
use cadrum::DVec2;
use nalgebra::DVector;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::TAU;

#[derive(Clone, Copy)]
enum Geometry {
    Line,
    Arc {
        center: usize,
        radius: f64,
        ccw: bool,
    },
}
#[derive(Clone, Copy)]
struct Curve {
    from: usize,
    to: usize,
    geometry: Geometry,
}
pub(super) struct Curves<'a> {
    curves: BTreeMap<&'a str, Curve>,
    loops: BTreeMap<&'a str, Vec<&'a str>>,
    point_names: Vec<&'a str>,
}
fn pick<'a>(obj: &'a Value, key: &str) -> Result<&'a str> {
    obj[key]
        .as_str()
        .with_context(|| format!("expected name in {key}"))
}

/// OCCT's linear tolerance with a guard against cancellation far from the sketch origin.
fn tolerance(points: &[DVec2]) -> f64 {
    points
        .iter()
        .map(|p| p.abs().max_element())
        .fold(1e-7, |m, c| m.max(c * 32. * f64::EPSILON))
}

impl<'a> Curves<'a> {
    pub(super) fn parse(
        raw: &'a Value,
        ids: &BTreeMap<&'a str, usize>,
        params: &Value,
    ) -> Result<Self> {
        let mut curves = BTreeMap::new();
        if let Some(raw_curves) = raw.get("curves") {
            for (name, spec) in raw_curves.as_object().context("expected named curve map")? {
                ensure!(!name.is_empty(), "empty curve name");
                let index = |key| {
                    ids.get(pick(spec, key)?)
                        .copied()
                        .with_context(|| format!("curve {name} references unknown {key} point"))
                };
                let from = index("from")?;
                let to = index("to")?;
                ensure!(from != to, "curve {name} has identical endpoint names");
                let kind = pick(spec, "kind")?;
                for field in spec.as_object().context("expected curve object")?.keys() {
                    ensure!(
                        matches!(field.as_str(), "kind" | "from" | "to")
                            || kind == "arc"
                                && matches!(field.as_str(), "center" | "radius" | "sweep"),
                        "unknown {kind} curve field {field}"
                    );
                }
                let geometry = match kind {
                    "line" => Geometry::Line,
                    "arc" => {
                        let center = index("center")?;
                        ensure!(
                            center != from && center != to,
                            "arc {name} has an endpoint at its center"
                        );
                        let radius = geometric_value(&spec["radius"], params)?;
                        ensure!(
                            radius > 1e-7,
                            "arc {name} radius is below linear resolution"
                        );
                        let ccw = match pick(spec, "sweep")? {
                            "ccw" => true,
                            "cw" => false,
                            _ => bail!("arc {name} sweep must be cw or ccw"),
                        };
                        Geometry::Arc {
                            center,
                            radius,
                            ccw,
                        }
                    }
                    _ => bail!("unknown curve kind {kind}"),
                };
                curves.insert(name.as_str(), Curve { from, to, geometry });
            }
        }
        let mut loops = BTreeMap::new();
        if let Some(raw_loops) = raw.get("loops") {
            for (name, entries) in raw_loops.as_object().context("expected named loop map")? {
                ensure!(!name.is_empty(), "empty loop name");
                let mut starts = BTreeSet::new();
                let mut ordered = Vec::new();
                let mut visited = BTreeSet::new();
                let mut endpoints = None;
                for entry in entries
                    .as_array()
                    .context("loop must list directed curve names")?
                {
                    let id = entry.as_str().context("expected loop curve name")?;
                    let c = curves
                        .get(id)
                        .with_context(|| format!("loop {name} has unknown curve {id}"))?;
                    ensure!(visited.insert(id), "loop {name} repeats curve {id}");
                    ensure!(
                        starts.insert(c.from),
                        "loop {name} revisits the start of {id}"
                    );
                    endpoints = Some(match endpoints {
                        None => (c.from, c.to),
                        Some((first, previous)) => {
                            ensure!(previous == c.from, "loop {name} is disconnected at {id}");
                            (first, c.to)
                        }
                    });
                    ordered.push(id);
                }
                ensure!(
                    endpoints.is_some_and(|(first, last)| first == last),
                    "loop {name} must close on its named start point"
                );
                loops.insert(name.as_str(), ordered);
            }
        }
        let mut point_names = vec![""; ids.len()];
        for (&name, &index) in ids {
            point_names[index] = name;
        }
        Ok(Self {
            curves,
            loops,
            point_names,
        })
    }

    pub(super) fn arc_rules(&self) -> Vec<(String, Rule)> {
        self.curves
            .iter()
            .filter_map(|(name, c)| match c.geometry {
                Geometry::Arc { center, radius, .. } => Some((
                    format!("arc:{name}"),
                    Rule::ArcRadii {
                        center,
                        ends: [c.from, c.to],
                        radius,
                    },
                )),
                Geometry::Line => None,
            })
            .collect()
    }

    pub(super) fn tangent(&self, spec: &Value, ids: &BTreeMap<&str, usize>) -> Result<Rule> {
        let line_name = pick(spec, "line")?;
        let arc_name = pick(spec, "arc")?;
        let l = self.curves.get(line_name).context("unknown tangent line")?;
        let a = self.curves.get(arc_name).context("unknown tangent arc")?;
        ensure!(
            matches!(l.geometry, Geometry::Line),
            "tangent line must name a straight edge"
        );
        let Geometry::Arc { center, ccw, .. } = a.geometry else {
            bail!("tangent arc must name a circular arc")
        };
        let at = *ids
            .get(pick(spec, "at")?)
            .context("unknown tangent endpoint")?;
        ensure!(
            [l.from, l.to].contains(&at) && [a.from, a.to].contains(&at),
            "tangency requires a shared named endpoint"
        );
        let aligned = match pick(spec, "sense")? {
            "aligned" => true,
            "opposed" => false,
            _ => bail!("tangent sense must be aligned or opposed"),
        };
        Ok(Rule::Tangent {
            line: [l.from, l.to],
            center,
            at,
            aligned,
            sign: if ccw == aligned { 1. } else { -1. },
        })
    }

    pub(super) fn describe(&self, x: &DVector<f64>, result: &mut Value) -> Result<()> {
        if self.curves.is_empty() {
            return Ok(());
        }
        let mut solved = json!({});
        for (name, c) in &self.curves {
            let a = point(x, c.from);
            let b = point(x, c.to);
            for coord in [a.x, a.y, b.x, b.y] {
                geometric_number(coord)?;
            }
            let mut row = json!({"from":self.point_names[c.from],"to":self.point_names[c.to]});
            ensure!(
                a.distance(b) > tolerance(&[a, b]),
                "curve {name} has collapsed or unresolved endpoints"
            );
            match c.geometry {
                Geometry::Line => {
                    row["kind"] = json!("line");
                    row["length_mm"] = json!(a.distance(b));
                }
                Geometry::Arc {
                    center,
                    radius,
                    ccw,
                } => {
                    let origin = point(x, center);
                    let u = (a - origin)
                        .try_normalize()
                        .context("arc start coincides with center")?;
                    let v = (b - origin)
                        .try_normalize()
                        .context("arc end coincides with center")?;
                    let principal = u.perp_dot(v).atan2(u.dot(v));
                    let sweep = if ccw {
                        principal.rem_euclid(TAU)
                    } else {
                        -(-principal).rem_euclid(TAU)
                    };
                    // Halfway along the chosen sweep selects the long or short circle arc.
                    let (sine, cosine) = (sweep / 2.).sin_cos();
                    let mid = origin + radius * (u * cosine + u.perp() * sine);
                    for coord in [origin.x, origin.y, mid.x, mid.y] {
                        geometric_number(coord)?;
                    }
                    let sagitta = 2. * radius * (sweep / 4.).sin().powi(2);
                    ensure!(
                        sagitta > tolerance(&[origin, a, b]),
                        "arc {name} sagitta is below linear resolution; arc and chord are indistinguishable"
                    );
                    row["kind"] = json!("arc");
                    row["center"] = json!(self.point_names[center]);
                    row["radius_mm"] = json!(radius);
                    row["sweep_deg"] = json!(sweep.to_degrees());
                    row["midpoint"] = json!(mid.to_array());
                    row["length_mm"] = json!(radius * sweep.abs());
                }
            }
            solved[*name] = row;
        }
        result["curves"] = solved;
        result["loops"] = json!(self.loops);
        Ok(())
    }
}
