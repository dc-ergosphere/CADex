//! Inspect one installed straight rack and spur pinion at the modelled pose.
use crate::{
    inspection,
    kernel::Shape,
    parts::geometric_value,
    project::{Model, Project},
};
use anyhow::{Context, Result, ensure};
use glam::{DMat4, DVec3};
use serde::Deserialize;
use serde_json::{Value, json};
use std::f64::consts::{PI, TAU};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    occurrence: String,
    feature: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    id: String,
    #[serde(rename = "ref")]
    root: String,
    metric: String,
    rack: Selection,
    pinion: Selection,
    minimum_face_overlap: Option<Value>,
    minimum_end_margin: Option<Value>,
}
struct Installed<'a> {
    feature: &'a Value,
    params: &'a Value,
    shape: &'a Shape,
    frame: DMat4,
    origin: DVec3,
}

fn installed<'a>(
    project: &'a Project,
    model: &'a Model,
    root: &'a str,
    sel: &Selection,
    op: &str,
) -> Result<Installed<'a>> {
    let (part, shape, matrix) = inspection::occurrence_definition(model, root, &sel.occurrence)?;
    let data = project
        .parts
        .iter()
        .find(|p| p["id"] == part)
        .context("Missing part source")?;
    let fields = data["features"]
        .as_array()
        .context("Expected part features")?
        .iter()
        .find(|f| f["id"] == sel.feature)
        .with_context(|| format!("Missing {} feature {} in {part}", op, sel.feature))?;
    ensure!(
        fields["op"] == op && fields.get("mode").is_none_or(|m| m == "add"),
        "{} must be an additive {op} feature",
        sel.feature
    );
    let params = model.parameters(part)?;
    let frame = matrix.map_or(DMat4::IDENTITY, |m| DMat4::from_cols_array(&m).transpose());
    let origin = DVec3::from_array(super::origin(fields, params)?.to_array());
    Ok(Installed {
        feature: fields,
        params,
        shape,
        frame,
        origin,
    })
}

fn wrap_period(value: f64, period: f64) -> f64 {
    (value + period / 2.).rem_euclid(period) - period / 2.
}

/// Project onto the real, trimmed part faces at the middle of the common face width.
/// The normal check excludes a planar end cap at an otherwise coincident point.
fn flank_error(shape: &Shape, expected: DVec3, normal: DVec3) -> Result<Option<f64>> {
    let query = cadrum::DVec3::from_array(expected.to_array());
    let direction = cadrum::DVec3::from_array(normal.to_array());
    let mut best: Option<f64> = None;
    for face in shape.0.iter().flat_map(|solid| solid.iter_face()) {
        let (point, n) =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| face.project(query)))
                .map_err(|_| anyhow::anyhow!("Native rack/pinion flank projection failed"))?;
        let dist = point.distance(query);
        ensure!(dist.is_finite(), "Invalid rack/pinion surface projection");
        if n.dot(direction).abs() >= 0.2_f64.to_radians().cos() && best.is_none_or(|b| dist < b) {
            best = Some(dist);
        }
    }
    Ok(best)
}

pub(crate) fn report(project: &Project, model: &Model, check: &Value) -> Result<Value> {
    let root = check["ref"]
        .as_str()
        .context("Rack mesh requires an assembly")?;
    model.leaves(root)?;
    let params = model.parameters(root)?;
    let q: Request = serde_json::from_value(crate::parameters::substitute(check, params)?)?;
    ensure!(
        q.rack.occurrence != q.pinion.occurrence,
        "Rack and pinion must be separate installed leaves"
    );
    let r = installed(project, model, &q.root, &q.rack, "spur_rack")?;
    let p = installed(project, model, &q.root, &q.pinion, "spur_gear")?;
    let rack = super::rack::geometry(r.feature, r.params)?;
    let gear = super::geometry(p.feature, p.params)?;
    let need = |v: &Option<Value>, fallback: f64| -> Result<f64> {
        let n = v
            .as_ref()
            .map(|v| geometric_value(v, params))
            .transpose()?
            .unwrap_or(fallback);
        ensure!(n >= 0., "Mesh limits must be nonnegative");
        Ok(n)
    };
    let min_overlap = need(&q.minimum_face_overlap, 0.)?;
    let min_end = need(&q.minimum_end_margin, rack.pitch())?;
    let pin_to_rack = r.frame.inverse() * p.frame;
    let center = pin_to_rack.transform_point3(p.origin) - r.origin;
    let pin_axis = pin_to_rack.transform_vector3(DVec3::Z);
    let sign = pin_axis.z.signum();
    let low = center.z.min(center.z + gear.width * pin_axis.z).max(0.);
    let high = center
        .z
        .max(center.z + gear.width * pin_axis.z)
        .min(rack.width);
    let overlap = (high - low).max(0.);
    let mid = (low + high) * 0.5;
    let rack_z = mid.clamp(0., rack.width);
    let pin_z = if pin_axis.z.abs() > 1e-9 {
        ((mid - center.z) / pin_axis.z).clamp(0., gear.width)
    } else {
        gear.width / 2.
    };
    let rack_to_pin = pin_to_rack.inverse();
    let toward_rack = rack_to_pin.transform_vector3(-DVec3::Y);
    let contact_angle = toward_rack.y.atan2(toward_rack.x);
    let phase = wrap_period(center.x - sign * gear.pitch * contact_angle, rack.pitch());
    let half_lash = (rack.backlash + gear.backlash) / 4.;
    let end = center.x.min(rack.length() - center.x);
    let pitch_error = center.y - gear.pitch;
    let tilt = pin_axis
        .cross(DVec3::Z)
        .length()
        .atan2(pin_axis.z.abs())
        .to_degrees();

    let rack_tooth = ((center.x / rack.pitch() - 0.5).round()).clamp(0., rack.count as f64 - 1.);
    let rack_station = (rack_tooth + 0.5) * rack.pitch();
    let pin_step = TAU / gear.count;
    let pin_tooth = (contact_angle / pin_step).round() * pin_step;
    let half_gear = (PI * gear.module / 2. - gear.backlash / 2.) / (2. * gear.pitch);
    let mut rack_errors = Vec::with_capacity(2);
    let mut pin_errors = Vec::with_capacity(2);
    for side in [-1., 1.] {
        let near_rack = r.origin
            + DVec3::new(
                rack_station + side * (rack.pitch() - rack.backlash) / 4.,
                0.,
                rack_z,
            );
        let nr = DVec3::new(side * rack.alpha.cos(), rack.alpha.sin(), 0.);
        rack_errors.push(flank_error(r.shape, near_rack, nr)?);
        let a = pin_tooth + side * half_gear;
        let (s, c) = a.sin_cos();
        let radial = DVec3::new(c, s, 0.);
        let tangent = DVec3::new(-s, c, 0.);
        let near_pin = p.origin + radial * gear.pitch + DVec3::Z * pin_z;
        pin_errors.push(flank_error(
            p.shape,
            near_pin,
            radial * gear.alpha.sin() + side * tangent * gear.alpha.cos(),
        )?);
    }
    let tolerance = 1e-6 + gear.module * 2e-4;
    let measured = inspection::clearance(model, &q.root, &q.rack.occurrence, &q.pinion.occurrence)?;
    let gap = measured["distance_mm"]
        .as_f64()
        .context("Missing flank clearance")?;
    let volume = measured["intersection_volume_mm3"]
        .as_f64()
        .context("Missing interference volume")?;
    let working_gap = (half_lash - phase.abs()).max(0.) * rack.alpha.cos();
    let mut failed = Vec::new();
    for (key, valid) in [
        ("module", (rack.module - gear.module).abs() <= 1e-9),
        ("pressure_angle", (rack.alpha - gear.alpha).abs() <= 1e-10),
        ("axis_parallelism", tilt <= 1e-5),
        ("pitch_line_distance", pitch_error.abs() <= 1e-5),
        ("finite_rack", end + 1e-7 >= min_end),
        (
            "face_overlap",
            overlap > 1e-7 && overlap + 1e-7 >= min_overlap,
        ),
        ("index_phase", phase.abs() <= half_lash + 1e-6),
        (
            "rack_flanks",
            rack_errors.iter().all(|v| v.is_some_and(|d| d <= 1e-6)),
        ),
        (
            "pinion_flanks",
            pin_errors.iter().all(|v| v.is_some_and(|d| d <= tolerance)),
        ),
        ("solid_interference", volume <= 1e-8),
        ("mesh_clearance", (gap - working_gap).abs() <= tolerance),
    ] {
        if !valid {
            failed.push(key);
        }
    }
    Ok(
        json!({"id":q.id,"ref":q.root,"metric":q.metric,"status":if failed.is_empty(){"passed"}else{"failed"},
            "failed_criteria":failed,"rack_occurrence":q.rack.occurrence,"pinion_occurrence":q.pinion.occurrence,
            "rack_feature":q.rack.feature,"pinion_feature":q.pinion.feature,"rack_teeth":rack.count,"pinion_teeth":gear.count as usize,
            "rack_module_mm":rack.module,"pinion_module_mm":gear.module,"rack_pressure_angle_deg":rack.alpha.to_degrees(),
            "pinion_pressure_angle_deg":gear.alpha.to_degrees(),"rack_pitch_mm":rack.pitch(),"pinion_pitch_mm":PI*gear.module,
            "pitch_radius_mm":gear.pitch,"pitch_line_distance_mm":center.y,"axis_tilt_deg":tilt,"rack_station_mm":center.x,
            "index_error_mm":phase,"combined_backlash_mm":half_lash*2.,"minimum_face_overlap_mm":min_overlap,
            "face_overlap_mm":overlap,"end_margin_mm":end,"minimum_end_margin_mm":min_end,
            "rack_flank_errors_mm":rack_errors,"pinion_flank_errors_mm":pin_errors,
            "reference_normal_flank_gap_mm":working_gap,"clearance_comparison_tolerance_mm":tolerance,"actual_clearance":measured
        }),
    )
}
