//! External straight spur gears, zero profile shift, full-depth metric teeth.
use crate::parts::{coords, geometric_number, geometric_value};
use anyhow::{Context, Result, ensure};
use cadrum::{BSplineEnd, DVec3, Edge, Solid};
use serde_json::Value;
use std::f64::consts::{PI, TAU};

pub mod rack;
pub(crate) mod rack_mesh;

fn origin(spec: &Value, params: &Value) -> Result<DVec3> {
    Ok(match spec.get("origin") {
        Some(v) => DVec3::from_array(coords(v, params)?),
        None => DVec3::ZERO,
    })
}

fn polar(radius: f64, angle: f64) -> DVec3 {
    let (s, c) = angle.sin_cos();
    DVec3::new(radius * c, radius * s, 0.)
}

fn arc(radius: f64, a: f64, b: f64) -> Result<Edge> {
    Ok(Edge::arc_3pts(
        polar(radius, a),
        polar(radius, (a + b) * 0.5),
        polar(radius, b),
    )?)
}

struct Gear {
    count: f64,
    module: f64,
    width: f64,
    alpha: f64,
    backlash: f64,
    bore: f64,
    pitch: f64,
    base: f64,
    root: f64,
    tip: f64,
}

fn geometry(spec: &Value, params: &Value) -> Result<Gear> {
    let n = |key: &str, default: Option<f64>| match spec.get(key) {
        Some(v) => geometric_value(v, params).with_context(|| format!("gear {key}")),
        None => default.with_context(|| format!("spur gear requires {key}")),
    };
    let count = n("teeth", None)?;
    let module = n("module", None)?;
    let width = n("width", None)?;
    let angle = n("pressure_angle_deg", Some(20.))?;
    let backlash = n("backlash", Some(0.))?;
    let bore = n("bore_diameter", Some(0.))?;
    ensure!(
        count.fract() == 0. && (3.0..=256.0).contains(&count),
        "spur gear needs an integer tooth count from 3 to 256"
    );
    ensure!(
        module > 0. && width > 0.,
        "module and face width must be positive"
    );
    ensure!(
        (14.5..=30.).contains(&angle),
        "supported pressure angle range is 14.5 to 30 degrees"
    );
    let alpha = angle.to_radians();
    ensure!(
        count + 1e-10 >= 2. / alpha.sin().powi(2),
        "tooth count requires an undercut or positive profile shift"
    );
    ensure!(
        (0.0..PI * module).contains(&backlash),
        "backlash must be nonnegative and less than one circular pitch"
    );
    let pitch = module * count / 2.;
    let base = pitch * alpha.cos();
    let root = pitch - 1.25 * module;
    let tip = geometric_number(pitch + module)?;
    ensure!(
        bore >= 0. && bore < 2. * root,
        "gear bore must lie inside the root circle"
    );
    Ok(Gear {
        count,
        module,
        width,
        alpha,
        backlash,
        bore,
        pitch,
        base,
        root,
        tip,
    })
}

/// Positive X passes through the centre of a tooth. The bore and the face width
/// run along +Z. Backlash is the total nominal circular lash of an equal-setting
/// pair; each gear gives up half of it at its reference circle.
pub fn build(spec: &Value, params: &Value) -> Result<Solid> {
    let Gear {
        count,
        width,
        alpha,
        backlash,
        bore,
        pitch,
        base,
        root,
        tip,
        ..
    } = geometry(spec, params)?;
    let spacing = TAU / count;
    let start = base.max(root);
    let roll = |r: f64| ((r / base).powi(2) - 1.).max(0.).sqrt();
    let lo = roll(start);
    let hi = roll(tip);
    let reference = PI / (2. * count) - backlash / (4. * pitch);
    let half_angle = |t: f64| reference + alpha.tan() - alpha - (t - t.atan());
    ensure!(
        half_angle(hi) > 1e-6 && 2. * half_angle(lo) < spacing - 1e-6,
        "gear tip or bottom land vanishes with these parameters"
    );
    let teeth = count as usize;
    let origin = origin(spec, params)?;
    for limit in [origin.x.abs() + tip, origin.y.abs() + tip, origin.z + width] {
        geometric_number(limit)?;
    }
    let mut profile = Vec::with_capacity(6 * teeth + 1);
    for i in 0..teeth {
        let center = spacing * i as f64;
        let flank = |sign: f64| -> Result<Edge> {
            // Sampling in roll parameter resolves the high-curvature flank near
            // the base circle. Exact circular lands close both ends of each tooth.
            let mut pts: Vec<_> = (0..=20)
                .map(|k| {
                    let t = lo + (hi - lo) * k as f64 / 20.;
                    polar(base * (1. + t * t).sqrt(), center + sign * half_angle(t))
                })
                .collect();
            if sign > 0. {
                pts.reverse();
            }
            Ok(Edge::bspline(&pts, BSplineEnd::NotAKnot)?)
        };
        let lower = center - half_angle(lo);
        let upper = center + half_angle(lo);
        if start - root > 1e-7 {
            profile.push(Edge::line(polar(root, lower), polar(start, lower))?);
        }
        profile.push(flank(-1.)?);
        profile.push(arc(tip, center - half_angle(hi), center + half_angle(hi))?);
        profile.push(flank(1.)?);
        if start - root > 1e-7 {
            profile.push(Edge::line(polar(start, upper), polar(root, upper))?);
        }
        profile.push(arc(root, upper, center + spacing - half_angle(lo))?);
    }
    if bore > 0. {
        profile.push(Edge::circle(bore / 2., -DVec3::Z)?);
    }
    Ok(Solid::extrude(&profile, DVec3::Z * width)?.translate(origin))
}

/// Add drawing notes from the same feature parameters used to generate a gear.
pub fn annotate_drawing(source: &Value, sheet: &mut Value) -> Result<()> {
    let Some(option) = sheet.get("gear_data") else {
        return Ok(());
    };
    if !option
        .as_bool()
        .context("gear_data must be true or false")?
    {
        return Ok(());
    }
    let mut text = vec![];
    for feature in source["features"]
        .as_array()
        .context("gear_data requires a part")?
        .iter()
    {
        if feature["op"] == "spur_rack" {
            text.extend(rack::drawing_notes(feature, &source["parameters"])?);
            continue;
        }
        if feature["op"] != "spur_gear" {
            continue;
        }
        let g = geometry(feature, &source["parameters"])?;
        let name = feature["id"].as_str().context("Missing gear feature ID")?;
        text.push(Value::String(format!("{name} has {} teeth, module {}, pressure angle {:.2} degrees, zero profile shift and face width {:.3}.",
            g.count,g.module,g.alpha.to_degrees(),g.width)));
        text.push(Value::String(format!("Pitch dia {:.3}, base dia {:.3}, root dia {:.3}, tip dia {:.3}. Circular tooth thickness {:.4} at reference pitch circle.",
            2.*g.pitch,2.*g.base,2.*g.root,2.*g.tip,PI*g.module/2.-g.backlash/2.)));
    }
    ensure!(
        !text.is_empty(),
        "gear_data requires at least one spur_gear or spur_rack feature"
    );
    if let Some(notes) = sheet.get("notes") {
        text.extend(
            notes
                .as_array()
                .context("notes must be a list")?
                .iter()
                .cloned(),
        );
    }
    sheet["notes"] = Value::Array(text);
    Ok(())
}
