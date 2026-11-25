//! Full-depth, zero-shift rack teeth with straight flanks and optional tangent root rounds.
use crate::parts::{geometric_number, geometric_value};
use anyhow::{Context, Result, ensure};
use cadrum::{DVec3, Edge, Solid};
use serde_json::Value;
use std::f64::consts::{FRAC_PI_2, PI};

pub(super) struct Rack {
    pub(super) count: usize,
    pub(super) module: f64,
    pub(super) width: f64,
    pub(super) alpha: f64,
    pub(super) backlash: f64,
    base_height: f64,
    radius: f64,
}

impl Rack {
    pub(super) fn pitch(&self) -> f64 {
        PI * self.module
    }

    pub(super) fn length(&self) -> f64 {
        self.count as f64 * self.pitch()
    }

    fn half_thickness(&self, height: f64) -> f64 {
        (self.pitch() - self.backlash) / 4. - height * self.alpha.tan()
    }
}

pub(super) fn geometry(spec: &Value, params: &Value) -> Result<Rack> {
    let n = |key: &str, default: Option<f64>| match spec.get(key) {
        Some(v) => geometric_value(v, params).with_context(|| format!("rack {key}")),
        None => default.with_context(|| format!("spur rack requires {key}")),
    };
    let module = n("module", None)?;
    let count = n("teeth", None)?;
    let width = n("width", None)?;
    let base_height = n("base_height", None)?;
    let angle = n("pressure_angle_deg", Some(20.))?;
    let backlash = n("backlash", Some(0.))?;
    let radius = n("root_radius", Some(0.))?;
    ensure!(
        count.fract() == 0. && (1.0..=256.).contains(&count),
        "rack needs 1 to 256 whole teeth"
    );
    ensure!(
        module > 1e-7 && base_height > 1e-7 && width > 1e-7,
        "rack module, backing height and face width must be positive"
    );
    ensure!(
        (14.5..=30.).contains(&angle),
        "rack pressure angle must be 14.5 to 30 degrees"
    );
    ensure!(
        backlash >= 0. && backlash < PI * module,
        "rack backlash must be nonnegative and below one pitch"
    );
    ensure!(
        radius == 0. || radius > 1e-7,
        "rack root radius must be zero or larger than kernel tolerance"
    );
    let alpha = angle.to_radians();
    ensure!(
        radius * (1. - alpha.sin()) <= 0.25 * module,
        "rack root round enters the pinion addendum zone"
    );
    let rack = Rack {
        count: count as usize,
        module,
        width,
        base_height,
        alpha,
        backlash,
        radius,
    };
    let trim = radius * ((FRAC_PI_2 - alpha) * 0.5).tan();
    ensure!(rack.half_thickness(module) > 1e-7, "rack tip land vanishes");
    ensure!(
        rack.pitch() * 0.5 - rack.half_thickness(-1.25 * module) - trim > 1e-7,
        "rack root land vanishes"
    );
    Ok(rack)
}

fn line(profile: &mut Vec<Edge>, from: &mut DVec3, to: DVec3) -> Result<()> {
    profile.push(Edge::line(*from, to)?);
    *from = to;
    Ok(())
}

pub fn build(spec: &Value, params: &Value) -> Result<Solid> {
    let g = geometry(spec, params)?;
    let origin = super::origin(spec, params)?;
    let root = -1.25 * g.module;
    let bottom = root - g.base_height;
    for limit in [
        origin.x + g.length(),
        origin.y + bottom,
        origin.y + g.module,
        origin.z + g.width,
    ] {
        geometric_number(limit)?;
    }
    let v = |x, y| DVec3::new(x, y, 0.);
    let start = v(0., root);
    let mut from = start;
    let mut wire = Vec::with_capacity(6 * g.count + 4);
    let half_turn = (FRAC_PI_2 - g.alpha) * 0.5;
    let trim = g.radius * half_turn.tan();
    let tangent_x = trim * g.alpha.sin();
    let tangent_y = trim * g.alpha.cos();
    let mid_x = g.radius * half_turn.sin();
    let mid_y = g.radius * (1. - half_turn.cos());
    for i in 0..g.count {
        let center = (i as f64 + 0.5) * g.pitch();
        let left = center - g.half_thickness(root);
        let right = center + g.half_thickness(root);
        line(&mut wire, &mut from, v(left - trim, root))?;
        if g.radius > 0. {
            let end = v(left + tangent_x, root + tangent_y);
            wire.push(Edge::arc_3pts(
                from,
                v(left - trim + mid_x, root + mid_y),
                end,
            )?);
            from = end;
        }
        line(
            &mut wire,
            &mut from,
            v(center - g.half_thickness(g.module), g.module),
        )?;
        line(
            &mut wire,
            &mut from,
            v(center + g.half_thickness(g.module), g.module),
        )?;
        line(&mut wire, &mut from, v(right - tangent_x, root + tangent_y))?;
        if g.radius > 0. {
            let end = v(right + trim, root);
            wire.push(Edge::arc_3pts(
                from,
                v(right + trim - mid_x, root + mid_y),
                end,
            )?);
            from = end;
        }
    }
    for end in [
        v(g.length(), root),
        v(g.length(), bottom),
        v(0., bottom),
        start,
    ] {
        line(&mut wire, &mut from, end)?;
    }
    Ok(Solid::extrude(&wire, DVec3::Z * g.width)?.translate(origin))
}

pub(super) fn drawing_notes(feature: &Value, params: &Value) -> Result<Vec<Value>> {
    let g = geometry(feature, params)?;
    let name = feature["id"].as_str().context("Missing rack feature ID")?;
    Ok(vec![
        Value::String(format!(
            "{name}: {} teeth, module {}, pressure angle {:.2} degrees, zero shift. Face width {:.3}.",
            g.count,
            g.module,
            g.alpha.to_degrees(),
            g.width
        )),
        Value::String(format!(
            "Linear pitch {:.4}, reference tooth thickness {:.4}, pair backlash setting {:.4}. First tooth centre {:.4} from left end.",
            g.pitch(),
            2. * g.half_thickness(0.),
            g.backlash,
            g.pitch() / 2.
        )),
        Value::String(format!(
            "Pitch line to feature backing {:.4}, addendum {:.4}, dedendum {:.4}, root radius {:.4}. Rack length {:.4}.",
            g.base_height + 1.25 * g.module,
            g.module,
            1.25 * g.module,
            g.radius,
            g.length()
        )),
    ])
}
