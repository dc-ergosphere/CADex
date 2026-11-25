//! Local 2D constraint solve. Named point guesses select the initial solution branch.
use super::{coords, value};
use anyhow::{Context, Result, bail, ensure};
use cadrum::DVec2;
use nalgebra::{DMatrix, DVector};
use serde_json::{Value, json};
use std::collections::BTreeMap;
#[path = "sketch_curves.rs"]
mod curves;
use curves::Curves;

fn point(x: &DVector<f64>, i: usize) -> DVec2 {
    DVec2::new(x[2 * i], x[2 * i + 1])
}

#[derive(Clone, Copy)]
enum Rule {
    Fix(usize, DVec2),
    Coincident(usize, usize),
    Delta(usize, usize, usize, f64),
    Distance(usize, usize, f64),
    Midpoint(usize, usize, usize),
    Segments([usize; 4], Relation),
    ArcRadii {
        center: usize,
        ends: [usize; 2],
        radius: f64,
    },
    Tangent {
        line: [usize; 2],
        center: usize,
        at: usize,
        sign: f64,
        aligned: bool,
    },
}

#[derive(Clone, Copy)]
enum Relation {
    Parallel,
    Perpendicular,
    EqualLength,
    Angle(f64),
}

impl Rule {
    fn parse(
        raw: &Value,
        ids: &BTreeMap<&str, usize>,
        params: &Value,
        curves: &Curves,
    ) -> Result<Self> {
        let kind = raw["kind"].as_str().context("missing constraint kind")?;
        let fields: &[&str] = match kind {
            "fix" => &["point", "at"],
            "tangent" => &["line", "arc", "at", "sense"],
            "coincident" | "horizontal" | "vertical" => &["a", "b"],
            "delta_x" | "delta_y" | "distance" => &["a", "b", "value"],
            "midpoint" => &["point", "a", "b"],
            "parallel" | "perpendicular" | "equal_length" => &["a", "b", "c", "d"],
            "angle" => &["a", "b", "c", "d", "value"],
            _ => bail!("unknown constraint {kind}"),
        };
        for field in raw
            .as_object()
            .context("constraint must be an object")?
            .keys()
        {
            ensure!(
                matches!(field.as_str(), "kind" | "id") || fields.contains(&field.as_str()),
                "unknown {kind} constraint field {field}"
            );
        }
        let id = |field: &str| -> Result<usize> {
            let name = raw[field]
                .as_str()
                .with_context(|| format!("missing point name in {field}"))?;
            ids.get(name)
                .copied()
                .with_context(|| format!("unknown sketch point {name}"))
        };
        let n = || value(&raw["value"], params);
        Ok(match kind {
            "tangent" => curves.tangent(raw, ids)?,
            "fix" => Self::Fix(id("point")?, coords(&raw["at"], params)?.into()),
            "coincident" => Self::Coincident(id("a")?, id("b")?),
            "horizontal" => Self::Delta(id("a")?, id("b")?, 1, 0.),
            "vertical" => Self::Delta(id("a")?, id("b")?, 0, 0.),
            "delta_x" | "delta_y" => {
                Self::Delta(id("a")?, id("b")?, usize::from(kind == "delta_y"), n()?)
            }
            "distance" => {
                let len = n()?;
                ensure!(
                    len > 0.,
                    "distance must be positive; use coincident for zero"
                );
                Self::Distance(id("a")?, id("b")?, len)
            }
            "midpoint" => Self::Midpoint(id("point")?, id("a")?, id("b")?),
            _ => Self::Segments(
                [id("a")?, id("b")?, id("c")?, id("d")?],
                match kind {
                    "parallel" => Relation::Parallel,
                    "perpendicular" => Relation::Perpendicular,
                    "equal_length" => Relation::EqualLength,
                    _ => Relation::Angle(n()?.to_radians()),
                },
            ),
        })
    }
    fn residual(&self, x: &DVector<f64>, out: &mut Vec<f64>) -> Result<()> {
        let p = |i| point(x, i);
        match *self {
            Self::ArcRadii {
                center,
                ends,
                radius,
            } => {
                for i in ends {
                    out.push(p(i).distance(p(center)) - radius);
                }
            }
            Self::Tangent {
                line: [a, b],
                center,
                at,
                sign,
                ..
            } => {
                let (line, tangent) = tangent_directions(x, [a, b], center, at, sign)?;
                // Both coordinate residuals bind one angular DOF and preserve the
                // requested discrete tangent branch even at parallel tangency.
                out.extend((line - tangent).to_array());
            }
            Self::Fix(i, anchor) => out.extend((p(i) - anchor).to_array()),
            Self::Coincident(i, j) => out.extend((p(j) - p(i)).to_array()),
            Self::Delta(i, j, axis, target) => out.push(p(j)[axis] - p(i)[axis] - target),
            Self::Distance(i, j, len) => out.push(p(i).distance(p(j)) - len),
            Self::Midpoint(i, a, b) => out.extend((p(i) - (p(a) + p(b)) * 0.5).to_array()),
            Self::Segments([a, b, c, d], rel) => {
                let (ab, cd) = (p(b) - p(a), p(d) - p(c));
                let (u, v) = (
                    ab.try_normalize().context("first segment collapsed")?,
                    cd.try_normalize().context("second segment collapsed")?,
                );
                out.push(match rel {
                    Relation::Parallel => u.perp_dot(v),
                    Relation::Perpendicular => u.dot(v),
                    Relation::EqualLength => ab.length() - cd.length(),
                    Relation::Angle(target) => {
                        let err = u.perp_dot(v).atan2(u.dot(v)) - target;
                        err.sin().atan2(err.cos())
                    }
                });
            }
        }
        Ok(())
    }
}

fn tangent_directions(
    x: &DVector<f64>,
    line: [usize; 2],
    center: usize,
    at: usize,
    sign: f64,
) -> Result<(DVec2, DVec2)> {
    let chord = point(x, line[1]) - point(x, line[0]);
    let radial = point(x, at) - point(x, center);
    ensure!(
        chord.length() > 1e-7 && radial.length() > 1e-7,
        "line or radius too short for tangent direction"
    );
    Ok((chord.normalize(), sign * radial.normalize().perp()))
}

struct Problem {
    rules: Vec<(String, Rule)>,
}

impl Problem {
    fn residual(&self, x: &DVector<f64>) -> Result<DVector<f64>> {
        let mut out = Vec::new();
        for (id, rule) in &self.rules {
            rule.residual(x, &mut out)
                .with_context(|| format!("constraint {id}"))?;
        }
        ensure!(
            out.iter().all(|r| r.is_finite()),
            "constraint residual overflow"
        );
        Ok(DVector::from_vec(out))
    }
    fn jacobian(&self, x: &DVector<f64>, rows: usize) -> Result<DMatrix<f64>> {
        let mut jac = DMatrix::zeros(rows, x.len());
        let mut perturbed = x.clone();
        for (col, &at) in x.iter().enumerate() {
            // Scale the symmetric difference step with coordinate magnitude to limit cancellation.
            let step = 1e-6_f64.max(at.abs() * 1e-9);
            perturbed[col] = at + step;
            let plus = self.residual(&perturbed)?;
            perturbed[col] = at - step;
            let minus = self.residual(&perturbed)?;
            perturbed[col] = at;
            jac.set_column(col, &((plus - minus) / (2. * step)));
        }
        Ok(jac)
    }
}

/// Inspect solution coordinates, remaining local degrees of freedom and constraint residuals.
pub fn solve_sketch(sketch: &Value, params: &Value) -> Result<Value> {
    for key in sketch
        .as_object()
        .context("sketch must be an object")?
        .keys()
    {
        ensure!(
            matches!(key.as_str(), "points" | "constraints" | "curves" | "loops"),
            "unknown sketch field {key}"
        );
    }
    let points = sketch["points"]
        .as_object()
        .context("expected named point map")?;
    ensure!(!points.is_empty(), "empty sketch");
    let ids: BTreeMap<_, _> = points
        .keys()
        .enumerate()
        .map(|(i, name)| (name.as_str(), i))
        .collect();
    let mut x = DVector::zeros(2 * points.len());
    for (name, raw) in points {
        let i = ids[name.as_str()];
        let [u, v] = coords(raw, params)?;
        x[2 * i] = u;
        x[2 * i + 1] = v;
    }
    let curves = Curves::parse(sketch, &ids, params)?;
    let mut rules = curves.arc_rules();
    let mut names: std::collections::HashSet<_> = rules.iter().map(|(id, _)| id.clone()).collect();
    for (i, raw) in sketch["constraints"]
        .as_array()
        .context("expected constraints list")?
        .iter()
        .enumerate()
    {
        let id = match raw.get("id") {
            Some(v) => v
                .as_str()
                .context("constraint id must be a string")?
                .to_string(),
            None => format!("#{i}"),
        };
        ensure!(names.insert(id.clone()), "duplicate constraint id {id}");
        rules.push((
            id.clone(),
            Rule::parse(raw, &ids, params, &curves).with_context(|| format!("constraint {id}"))?,
        ));
    }
    let problem = Problem { rules };
    let mut residual = problem.residual(&x)?;
    let mut lambda = 1e-6;
    let mut iterations = 0;
    // Damped Gauss-Newton with step rejection for poor local linearizations.
    while residual.amax() > 1e-8 && iterations < 80 {
        iterations += 1;
        let jac = problem.jacobian(&x, residual.len())?;
        let jt = jac.transpose();
        let mut normal = &jt * &jac;
        for i in 0..x.len() {
            normal[(i, i)] += lambda;
        }
        let Some(delta) = normal.cholesky().and_then(|n| {
            let delta = n.solve(&(-&jt * &residual));
            delta.iter().all(|d| d.is_finite()).then_some(delta)
        }) else {
            bail!("sketch normal equations failed");
        };
        if delta.amax() < 1e-12 {
            break;
        }
        let candidate = &x + delta;
        let next = problem.residual(&candidate);
        if let Ok(next) = next
            && next.norm_squared() < residual.norm_squared()
        {
            x = candidate;
            residual = next;
            lambda = (lambda * 0.25).max(1e-12);
        } else {
            lambda *= 10.;
            if lambda > 1e14 {
                break;
            }
        }
    }
    let rank = if residual.is_empty() {
        0
    } else {
        let singular = problem
            .jacobian(&x, residual.len())?
            .svd(false, false)
            .singular_values;
        let tolerance = singular.amax() * 1e-8;
        singular.iter().filter(|s| **s > tolerance).count()
    };
    let dof = x.len() - rank;
    let status = if residual.amax() > 1e-8 {
        "unsatisfied"
    } else if dof == 0 {
        "fully_constrained"
    } else {
        "underconstrained"
    };
    let mut solved = json!({});
    for (name, i) in ids {
        solved[name] = json!([x[2 * i], x[2 * i + 1]]);
    }
    let mut residuals = json!({});
    let mut tangencies = json!({});
    for (name, rule) in &problem.rules {
        let mut r = Vec::new();
        rule.residual(&x, &mut r)?;
        if let Rule::Tangent {
            line,
            center,
            at,
            sign,
            aligned,
        } = *rule
        {
            let (chord, tangent) = tangent_directions(&x, line, center, at, sign)?;
            let arc_forward = if aligned { tangent } else { -tangent };
            tangencies[name] = json!({"line_direction":chord.to_array(),"arc_forward_direction":arc_forward.to_array(),
                    "sense":if aligned {"aligned"} else {"opposed"},"required_arc_direction":tangent.to_array(),
                    "mismatch_deg":chord.perp_dot(tangent).atan2(chord.dot(tangent)).to_degrees()});
        }
        residuals[name] = json!(r.into_iter().fold(0.0_f64, |m, r| m.max(r.abs())));
    }
    let mut result = json!({"status":status,"points":solved,"dof":dof,"rank":rank,"equations":residual.len(),
              "iterations":iterations,"max_residual":residual.amax(),"constraint_residuals":residuals});
    if tangencies.as_object().is_some_and(|a| !a.is_empty()) {
        result["tangencies"] = tangencies;
    }
    if status != "unsatisfied" {
        curves.describe(&x, &mut result)?;
    }
    Ok(result)
}
