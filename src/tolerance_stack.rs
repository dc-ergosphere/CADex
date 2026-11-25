//! Worst-case intervals for a one-dimensional dimensional chain.
use crate::{
    inspection, parameters,
    parts::geometric_number,
    project::{self, Model},
};
use anyhow::{Context, Result, bail, ensure};
use glam::{DMat4, DVec3};
use num_bigint::BigInt;
use num_rational::BigRational;
use num_traits::{Signed, ToPrimitive, Zero};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Requirement {
    id: String,
    #[serde(rename = "ref")]
    object: String,
    metric: String,
    axis: [f64; 3],
    minimum: Option<f64>,
    maximum: Option<f64>,
    pick_tolerance_mm: Option<f64>,
    sources: Vec<Source>,
    terms: Vec<Term>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    id: String,
    occurrence: Option<String>,
    face_points: Option<[[f64; 3]; 2]>,
    nominal_mm: Option<f64>,
    offset_mm: Option<f64>,
    tolerance_mm: Option<f64>,
    deviations_mm: Option<[f64; 2]>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Term {
    source: String,
    coefficient: f64,
}

// Exact rational arithmetic on the shortest round-trip decimal representation
// of each evaluated input. All scalar inputs have already passed f64 validation.
fn decimal(n: f64) -> BigRational {
    let value = n.to_string();
    let (mantissa, exp) = value
        .split_once(['e', 'E'])
        .map_or((value.as_str(), 0), |(s, e)| {
            (s, e.parse::<i32>().expect("finite f64 exponent"))
        });
    let decimals = mantissa.split_once('.').map_or(0, |(_, s)| s.len() as i32);
    let digits = mantissa
        .replace('.', "")
        .parse::<BigInt>()
        .expect("finite f64 digits");
    let power = exp - decimals;
    let ten = BigInt::from(10).pow(power.unsigned_abs());
    if power >= 0 {
        BigRational::from_integer(digits * ten)
    } else {
        BigRational::new(digits, ten)
    }
}

fn mm(v: &BigRational) -> Result<f64> {
    let n = v.to_f64().context("Stack result exceeds numeric range")?;
    ensure!(
        n != 0. || v.is_zero(),
        "Stack result is below numeric reporting range"
    );
    geometric_number(n)
}

fn unit(v: [f64; 3]) -> Result<DVec3> {
    let v = DVec3::from_array(v);
    (v / v.abs().max_element())
        .try_normalize()
        .context("Expected a finite, nonzero direction")
}

struct Face {
    index: u64,
    hit: DVec3,
    normal: DVec3,
    evidence: Value,
}

fn pick(model: &Model, part: &str, basis: DMat4, point: [f64; 3], tolerance: f64) -> Result<Face> {
    for n in point {
        geometric_number(n)?;
    }
    let report = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        inspection::surface(model, part, None, point, tolerance)
    }))
    .map_err(|_| anyhow::anyhow!("Native face projection failed"))??;
    let matches = report["matches"]
        .as_array()
        .context("Missing native face candidates")?;
    if matches.is_empty() {
        bail!(
            "No trimmed face within {tolerance} mm at local {point:?} on {part}. Nearest face is {} mm away",
            report["closest_distance_mm"]
        );
    }
    ensure!(
        matches.len() == 1,
        "Ambiguous local face witness {point:?} on {part}. {} faces are within {tolerance} mm",
        matches.len()
    );
    let face = &matches[0];
    ensure!(
        face["geometry"]["surface"]["kind"] == "plane",
        "Expected a planar face at local {point:?} on {part}"
    );
    let normal = unit(serde_json::from_value(face["geometry"]["axis"].clone())?)?;
    let hit = DVec3::from_array(serde_json::from_value(face["point_mm"].clone())?);
    let world_normal = basis.transform_vector3(normal).normalize();
    let world_hit = basis.transform_point3(hit);
    ensure!(
        world_hit.is_finite() && world_normal.is_finite(),
        "Invalid placed face"
    );
    let index = face["face_index"].as_u64().context("Invalid face index")?;
    Ok(Face {
        index,
        hit,
        normal,
        evidence: json!({
            "face_index":index, "query_local_mm":point, "surface_point_world_mm":world_hit.to_array(),
            "normal_world":world_normal.to_array(), "pick_distance_mm":face["distance_mm"]
        }),
    })
}

type FacePair = (String, u64, u64);

fn nominal(
    model: &Model,
    root: &str,
    axis: DVec3,
    source: &Source,
    pick_tolerance: f64,
    faces: &mut BTreeSet<FacePair>,
) -> Result<(BigRational, Value)> {
    match (source.nominal_mm, source.offset_mm, source.face_points) {
        (Some(value), None, None) | (None, Some(value), None) => {
            ensure!(
                source.offset_mm.is_some() || value >= 0.,
                "An authored nominal dimension must be nonnegative"
            );
            let part = source
                .occurrence
                .as_deref()
                .map(|path| {
                    inspection::occurrence_definition(model, root, path).map(|entry| entry.0)
                })
                .transpose()?;
            Ok((
                decimal(geometric_number(value)?),
                json!({"kind":if source.offset_mm.is_some() { "authored_offset" } else { "authored_length" },
                    "part":part,"occurrence":source.occurrence}),
            ))
        }
        (None, None, Some([first, second])) => {
            let path = source
                .occurrence
                .as_deref()
                .context("face_points needs an occurrence")?;
            let (part, _, matrix) = inspection::occurrence_definition(model, root, path)?;
            let basis = matrix.map_or(DMat4::IDENTITY, |m| DMat4::from_cols_array(&m).transpose());
            let a = pick(model, part, basis, first, pick_tolerance)?;
            let b = pick(model, part, basis, second, pick_tolerance)?;
            ensure!(
                a.index != b.index,
                "Select two distinct planar faces on {path}"
            );
            let local_axis = basis.inverse().transform_vector3(axis).normalize();
            ensure!(
                a.normal.cross(local_axis).length() <= 1e-10
                    && b.normal.cross(local_axis).length() <= 1e-10,
                "Selected face normals on {path} must be parallel to the assembly stack axis"
            );
            // Carry the native witness coordinates into the decimal calculation
            // before subtracting two shifted planes, then project along the support normal.
            let span = (0..3)
                .map(|i| (decimal(b.hit[i]) - decimal(a.hit[i])) * decimal(a.normal[i]))
                .sum::<BigRational>()
                .abs();
            ensure!(
                mm(&span)? > 1e-7,
                "Selected faces on {path} have coincident supporting planes"
            );
            ensure!(
                faces.insert((path.to_owned(), a.index.min(b.index), a.index.max(b.index))),
                "The same face pair on {path} already defines a source. Reuse its source ID"
            );
            Ok((
                span,
                json!({"kind":"plane_spacing","part":part,"occurrence":path,
                 "faces":[a.evidence,b.evidence]}),
            ))
        }
        _ => bail!("Specify exactly one of nominal_mm, offset_mm or face_points"),
    }
}

fn deviations(s: &Source) -> Result<[f64; 2]> {
    let [lo, hi] = match (s.tolerance_mm, s.deviations_mm) {
        (Some(t), None) if t >= 0. => [-t, t],
        (Some(_), None) => bail!("tolerance_mm must be nonnegative"),
        (None, Some(interval)) => interval,
        _ => bail!("Specify exactly one of tolerance_mm or deviations_mm"),
    };
    ensure!(
        lo <= hi,
        "Lower manufacturing deviation exceeds upper deviation"
    );
    Ok([geometric_number(lo)?, geometric_number(hi)?])
}

struct Uses {
    net: i64,
    coefficients: Vec<i64>,
}

fn coefficients(req: &Requirement) -> Result<BTreeMap<&str, Uses>> {
    ensure!(
        !req.terms.is_empty() && !req.sources.is_empty(),
        "Stack requires sources and signed terms"
    );
    let mut used = BTreeMap::new();
    for s in &req.sources {
        project::id(&json!({"id":s.id}))?;
        ensure!(
            used.insert(
                s.id.as_str(),
                Uses {
                    net: 0,
                    coefficients: vec![]
                }
            )
            .is_none(),
            "Duplicate stack source {}",
            s.id
        );
    }
    for t in &req.terms {
        let coeff = t.coefficient;
        ensure!(
            coeff.is_finite() && coeff != 0. && coeff.fract() == 0. && coeff.abs() < 2_f64.powi(53),
            "Expected a nonzero, exactly representable signed integer coefficient for {}",
            t.source
        );
        let uses = used
            .get_mut(t.source.as_str())
            .with_context(|| format!("Unknown stack source {}", t.source))?;
        let coeff = coeff as i64;
        uses.coefficients.push(coeff);
    }
    for (id, uses) in &mut used {
        ensure!(!uses.coefficients.is_empty(), "Unused stack source {id}");
        // Sum before checking representability so cancelling terms work in any order.
        let net: i128 = uses.coefficients.iter().map(|&k| i128::from(k)).sum();
        ensure!(
            net.unsigned_abs() < 1_u128 << 53,
            "Net coefficient on {id} exceeds exact integer range"
        );
        uses.net = net as i64;
    }
    Ok(used)
}

pub(crate) fn report(model: &Model, authored: &Value) -> Result<Value> {
    let root = authored["ref"].as_str().context("Expected stack ref")?;
    let root_scope = model.parameters(root)?;
    let mut resolved = authored.clone();
    let sources = resolved["sources"]
        .as_array_mut()
        .context("Expected a stack sources array")?;
    for source in sources {
        let scope = match source.get("occurrence") {
            None => root_scope,
            Some(path) => {
                let (part, _, _) = inspection::occurrence_definition(
                    model,
                    root,
                    path.as_str().context("Expected an occurrence path")?,
                )?;
                model.parameters(part)?
            }
        };
        *source = parameters::substitute(source, scope)
            .with_context(|| format!("Stack source {}", source["id"]))?;
    }
    let req: Requirement = serde_json::from_value(parameters::substitute(&resolved, root_scope)?)?;
    let axis = unit(req.axis)?;
    let tolerance = geometric_number(
        req.pick_tolerance_mm
            .unwrap_or(crate::axes::DEFAULT_PICK_MM),
    )?;
    ensure!(tolerance >= 0., "Negative stack face-pick tolerance");
    ensure!(
        req.minimum.is_some() || req.maximum.is_some(),
        "Stack requires minimum and/or maximum"
    );
    for n in [req.minimum, req.maximum].into_iter().flatten() {
        geometric_number(n)?;
    }
    if let (Some(lo), Some(hi)) = (req.minimum, req.maximum) {
        ensure!(lo <= hi, "Stack minimum exceeds maximum");
    }
    let uses = coefficients(&req)?;
    let mut face_pairs = BTreeSet::new();
    let mut records = Vec::new();
    let mut adverse: [Vec<Value>; 2] = Default::default();
    // Entries are the nominal functional value and its two manufactured bounds.
    let mut total: [BigRational; 3] = std::array::from_fn(|_| BigRational::zero());
    for source in &req.sources {
        let id = &source.id;
        let (nominal, evidence) = nominal(model, root, axis, source, tolerance, &mut face_pairs)
            .with_context(|| format!("Stack source {id}"))?;
        let deviations = deviations(source).with_context(|| format!("Stack source {id}"))?;
        let n = mm(&nominal)?;
        let low = &nominal + decimal(deviations[0]);
        let high = &nominal + decimal(deviations[1]);
        ensure!(
            source.offset_mm.is_some() || low >= BigRational::zero(),
            "Source {id} permits a negative manufactured dimension"
        );
        let use_info = &uses[id.as_str()];
        let k = BigInt::from(use_info.net);
        let source_range = [mm(&low)?, mm(&high)?];
        let (first, last, dev) = if use_info.net < 0 {
            (high, low, [deviations[1], deviations[0]])
        } else {
            (low, high, deviations)
        };
        let contribution = [nominal * &k, first * &k, last * &k];
        let numbers = [
            mm(&contribution[0])?,
            mm(&contribution[1])?,
            mm(&contribution[2])?,
        ];
        for i in 0..3 {
            total[i] += &contribution[i];
        }
        for side in 0..2 {
            let shift = &contribution[side + 1] - &contribution[0];
            if (side == 0 && shift < BigRational::zero())
                || (side == 1 && shift > BigRational::zero())
            {
                adverse[side].push(json!({"source":id,"source_deviation_mm":dev[side],"functional_shift_mm":mm(&shift)?}));
            }
        }
        records.push(json!({
            "id": id,
            "nominal_mm": n,
            "deviations_mm": deviations,
            "source_range_mm": source_range,
            "coefficients": use_info.coefficients,
            "net_coefficient": use_info.net,
            "contribution": {"nominal_mm":numbers[0], "minimum_mm":numbers[1], "maximum_mm":numbers[2]},
            "evidence": evidence,
        }));
    }
    let mut violations = Vec::new();
    for (i, limit) in [req.minimum, req.maximum].into_iter().enumerate() {
        if let Some(limit) = limit {
            let bound = decimal(limit);
            let worst = &total[i + 1];
            let (shortfall, nominal_fails) = if i == 0 {
                (&bound - worst, total[0] < bound)
            } else {
                (worst - &bound, total[0] > bound)
            };
            if shortfall > BigRational::zero() {
                violations.push(json!({"bound":if i==0 {"minimum"}else{"maximum"},"limit_mm":limit,
                    "worst_mm":mm(worst)?,"shortfall_mm":mm(&shortfall)?,"nominal_outside":nominal_fails,
                    "adverse_contributors":adverse[i]}));
            }
        }
    }
    Ok(json!({
        "id": req.id,
        "metric": req.metric,
        "ref": req.object,
        "status": if violations.is_empty() { "passed" } else { "failed" },
        "units": "mm",
        "axis_world": axis.to_array(),
        "basis": "Checked object frame. Positive coefficients add measured or authored lengths.",
        "method": "worst_case_linear_intervals",
        "pick_tolerance_mm": tolerance,
        "minimum": req.minimum,
        "maximum": req.maximum,
        "nominal_mm": mm(&total[0])?,
        "minimum_mm": mm(&total[1])?,
        "maximum_mm": mm(&total[2])?,
        "sources": records,
        "violations": violations,
    }))
}
