use super::{Kind, Thread, located};
use crate::{parts, project::Model};
use anyhow::{Context, Result, ensure};
use cadrum::DVec3;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct End {
    occurrence: String,
    thread: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Interface {
    id: String,
    metric: String,
    #[serde(rename = "ref")]
    root: String,
    internal: End,
    external: End,
    minimum_engagement: Value,
    minimum_bottom_clearance: Value,
    maximum_axis_offset: Option<Value>,
    maximum_axis_angle: Option<Value>,
}
fn endpoint(model: &Model, root: &str, which: &End, kind: Kind) -> Result<Thread> {
    let t = located(model, root, &which.occurrence)?
        .into_iter()
        .find(|t| t.id == which.thread)
        .with_context(|| format!("Unknown thread {}/{}", which.occurrence, which.thread))?;
    ensure!(
        t.kind == kind,
        "Incorrect thread type for {}/{}",
        which.occurrence,
        which.thread
    );
    Ok(t)
}
pub fn interface_check(model: &Model, spec: &Value) -> Result<Value> {
    let root = spec["ref"]
        .as_str()
        .context("Thread interface requires an assembly")?;
    model.leaves(root)?;
    let params = model.parameters(root)?;
    let d: Interface = serde_json::from_value(crate::parameters::substitute(spec, params)?)?;
    ensure!(
        d.internal.occurrence != d.external.occurrence,
        "Select two distinct threaded occurrences"
    );
    let n = |v: &Value| parts::geometric_value(v, params);
    let engagement = n(&d.minimum_engagement)?;
    let clearance = n(&d.minimum_bottom_clearance)?;
    let offset = d
        .maximum_axis_offset
        .as_ref()
        .map(n)
        .transpose()?
        .unwrap_or(1e-5);
    let angle = d
        .maximum_axis_angle
        .as_ref()
        .map(n)
        .transpose()?
        .unwrap_or(1e-4);
    ensure!(
        engagement > 0. && clearance >= 0. && offset >= 0. && (0. ..90.).contains(&angle),
        "Invalid thread interface requirements"
    );
    let female = endpoint(model, root, &d.internal, Kind::Internal)?;
    let male = endpoint(model, root, &d.external, Kind::External)?;
    let axis = DVec3::from_array(female.axis);
    let male_axis = DVec3::from_array(male.axis);
    let separation = DVec3::from_array(male.origin_mm) - DVec3::from_array(female.origin_mm);
    let alignment = axis
        .cross(-male_axis)
        .length()
        .atan2(axis.dot(-male_axis))
        .to_degrees();
    let tip = separation.dot(axis);
    let near = male.full_thread_start_mm;
    let far = near + male.full_thread_length_mm;
    let start = tip + male_axis.dot(axis) * near;
    let end = tip + male_axis.dot(axis) * far;
    let fs = female.full_thread_start_mm;
    let fe = fs + female.full_thread_length_mm;
    let lo = fs.max(start.min(end));
    let hi = fe.min(start.max(end));
    let overlap = (hi - lo).max(0.);
    let deviation = |t: f64| (separation + male_axis * t).cross(axis).length();
    let offset_actual = deviation(near).max(deviation(far));
    // A tilted tip can reach past its centre. Bound the whole cylindrical
    // thread envelope, including an external lead chamfer of smaller diameter.
    let envelope_depth =
        tip + male.geometry.modeled_diameter_mm * 0.5 * axis.cross(male_axis).length();
    let bottom = female.geometry.bottom_limit_mm.map(|d| d - envelope_depth);
    let ax_bottom = female
        .geometry
        .drilled_depth_mm
        .filter(|_| female.geometry.termination != Some("through"))
        .map(|d| d - tip);
    let criteria = [
        (
            "nominal_diameter",
            (female.nominal_diameter_mm - male.nominal_diameter_mm).abs() <= 1e-7,
        ),
        ("pitch", (female.pitch_mm - male.pitch_mm).abs() <= 1e-7),
        ("hand", female.hand == male.hand),
        ("axis_angle", alignment <= angle + 1e-9),
        ("axis_offset", offset_actual <= offset + 1e-9),
        ("engagement", overlap + 1e-7 >= engagement),
        (
            "bottom_clearance",
            bottom.is_none_or(|mm| mm + 1e-7 >= clearance),
        ),
    ];
    let failed: Vec<_> = criteria
        .iter()
        .filter(|(_, p)| !*p)
        .map(|(key, _)| *key)
        .collect();
    Ok(
        json!({"id":d.id,"ref":d.root,"metric":d.metric,"status":if failed.is_empty(){"passed"}else{"failed"},"failed_criteria":failed,
        "internal":{"occurrence":d.internal.occurrence,"thread":female.id,"designation":female.designation},
        "external":{"occurrence":d.external.occurrence,"thread":male.id,"designation":male.designation},
        "axis_offset_mm":offset_actual,"axis_angle_deg":alignment,"external_tip_depth_mm":tip,"external_envelope_depth_bound_mm":envelope_depth,
        "projected_engagement_mm":overlap,"full_thread_overlap_on_internal_axis_mm":if overlap>0.{Some([lo,hi])}else{None},
        "blind_or_reduction_clearance_mm":bottom,"axial_floor_to_tip_mm":ax_bottom,"termination":female.geometry.termination,
        "minimum_engagement_mm":engagement,"minimum_bottom_clearance_mm":clearance,"maximum_axis_offset_mm":offset,"maximum_axis_angle_deg":angle}),
    )
}
