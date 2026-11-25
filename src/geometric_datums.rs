//! Assemble ordinary right-handed mate frames from unique, first-hit native surfaces.
use crate::{
    assemblies, inspection, integrity,
    parts::geometric_number,
    project::{Model, Project},
};
use anyhow::{Context, Result, ensure};
use glam::{DMat4, DVec3};
use serde::Deserialize;
use serde_json::{Value, json};
use std::ffi::c_char;

#[derive(Default)]
#[repr(C)]
struct NativeHit {
    distance: f64,
    radius: f64,
    hit: [f64; 3],
    outward: [f64; 3],
    origin: [f64; 3],
    axis: [f64; 3],
    kind: i32,
}
unsafe extern "C" {
    fn cadex_datum_ray(
        bytes: *const u8,
        size: usize,
        from: *const f64,
        direction: *const f64,
        length: f64,
        hit: *mut NativeHit,
        message: *mut c_char,
        capacity: usize,
    ) -> bool;
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pick {
    from: [f64; 3],
    direction: [f64; 3],
    max_mm: f64,
    outward: Option<[f64; 3]>,
    sense: Option<Sense>,
    diameter_range_mm: Option<[f64; 2]>,
}
#[derive(Deserialize, PartialEq, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum Sense {
    Bore,
    Shaft,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Clock {
    Vector([f64; 3]),
    Axis(Pick),
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "snake_case")]
enum Side {
    #[default]
    Outward,
    Inward,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Datum {
    kind: String,
    plane: Pick,
    axis: Pick,
    clock: Clock,
    #[serde(default)]
    z_side: Side,
    #[serde(default = "default_tilt")]
    max_tilt_deg: f64,
}
fn default_tilt() -> f64 {
    0.1
}

fn vector(x: [f64; 3]) -> Result<DVec3> {
    for n in x {
        geometric_number(n)?;
    }
    Ok(DVec3::from(x))
}
fn unit(x: [f64; 3]) -> Result<DVec3> {
    vector(x)?
        .try_normalize()
        .context("Expected a nonzero direction")
}

impl Pick {
    fn intersect(&self, brep: &[u8]) -> Result<NativeHit> {
        vector(self.from)?;
        let dir = unit(self.direction)?.to_array();
        ensure!(
            geometric_number(self.max_mm)? > 1e-7,
            "max_mm must exceed native tolerance"
        );
        let mut result = NativeHit::default();
        let mut message = [0 as c_char; 256];
        // OCCT receives a private deserialized solid. All input and output buffers
        // are owned by this call and outlive its native exception boundary.
        let ok = unsafe {
            cadex_datum_ray(
                brep.as_ptr(),
                brep.len(),
                self.from.as_ptr(),
                dir.as_ptr(),
                self.max_mm,
                &mut result,
                message.as_mut_ptr(),
                message.len(),
            )
        };
        integrity::native_result(ok, &message)?;
        for p in [result.hit, result.origin] {
            vector(p)?;
        }
        unit(result.outward)?;
        unit(result.axis)?;
        ensure!(
            result.distance.is_finite()
                && result.distance > 0.
                && result.distance <= self.max_mm + 1e-7,
            "Native ray hit outside the requested range"
        );
        Ok(result)
    }

    fn witness(&self, h: &NativeHit) -> Value {
        json!({"from_mm":self.from,"direction":DVec3::from(self.direction).normalize().to_array(),
               "max_mm":self.max_mm,"distance_mm":h.distance,"hit_mm":h.hit,"outward":h.outward})
    }

    fn plane(&self, brep: &[u8], cos_limit: f64) -> Result<(DVec3, DVec3, Value)> {
        ensure!(
            self.sense.is_none() && self.diameter_range_mm.is_none(),
            "Plane selector accepts outward, not cylinder fields"
        );
        let expected = unit(
            self.outward
                .context("Plane selector requires expected outward direction")?,
        )?;
        let h = self.intersect(brep)?;
        ensure!(h.kind == 1, "First ray hit must be a plane");
        let n = unit(h.outward)?;
        ensure!(
            n.dot(expected) >= cos_limit - 1e-14,
            "Selected plane outward normal is flipped or exceeds max_tilt_deg"
        );
        let mut w = self.witness(&h);
        w["surface"] = json!("plane");
        w["expected_outward"] = json!(expected.to_array());
        Ok((DVec3::from(h.hit), n, w))
    }

    fn center_on_plane(
        &self,
        brep: &[u8],
        plane: DVec3,
        n: DVec3,
        cos_limit: f64,
    ) -> Result<(DVec3, Value)> {
        ensure!(
            self.outward.is_none(),
            "Cylinder selector accepts bore/shaft sense"
        );
        let sense = self
            .sense
            .context("Cylinder selector requires bore or shaft sense")?;
        if let Some([lo, hi]) = self.diameter_range_mm {
            ensure!(
                geometric_number(lo)? > 0. && geometric_number(hi)? >= lo,
                "Expected positive ordered diameter_range_mm"
            );
        }
        let h = self.intersect(brep)?;
        ensure!(h.kind == 2, "First ray hit must be a cylinder");
        let mut axis = unit(h.axis)?;
        let hit = DVec3::from(h.hit);
        let support = DVec3::from(h.origin);
        let at = support + axis * (hit - support).dot(axis);
        let radial = (hit - at)
            .try_normalize()
            .context("Invalid cylinder radial direction")?;
        let facing = radial.dot(DVec3::from(h.outward));
        ensure!(
            facing.abs() > 1. - 1e-8 && (facing < 0.) == (sense == Sense::Bore),
            "Cylinder has opposite bore/shaft sense"
        );
        let diameter = 2. * h.radius;
        ensure!(
            geometric_number(diameter)? > 0.,
            "Invalid cylinder diameter"
        );
        if let Some([lo, hi]) = self.diameter_range_mm {
            ensure!(
                diameter >= lo - 1e-7 && diameter <= hi + 1e-7,
                "Measured cylinder diameter {diameter} outside [{lo}, {hi}] mm"
            );
        }
        // STEP can encode the same supporting cylinder with either parametric axis.
        // Orient the reported line toward the selected outward plane normal.
        if axis.dot(n) < 0. {
            axis = -axis;
        }
        let cosine = axis.dot(n).clamp(0., 1.);
        ensure!(
            cosine >= cos_limit - 1e-14,
            "Cylinder axis tilt {} degrees exceeds max_tilt_deg",
            cosine.acos().to_degrees()
        );
        let center = at + axis * ((plane - at).dot(n) / cosine);
        vector(center.to_array())?;
        let mut w = self.witness(&h);
        w["surface"] = json!(if sense == Sense::Bore {
            "bore"
        } else {
            "shaft"
        });
        w["diameter_mm"] = json!(diameter);
        w["axis_station_mm"] = json!(at.to_array());
        w["axis"] = json!(axis.to_array());
        w["plane_intersection_mm"] = json!(center.to_array());
        w["axis_tilt_deg"] = json!(cosine.acos().to_degrees());
        if let Some(range) = self.diameter_range_mm {
            w["diameter_range_mm"] = json!(range);
        }
        Ok((center, w))
    }
}

pub(crate) fn resolve(brep: &[u8], source: &Value) -> Result<(Value, Value)> {
    let d: Datum =
        serde_json::from_value(source.clone()).context("Invalid plane_axis datum schema")?;
    ensure!(
        d.kind == "plane_axis",
        "Unknown geometric datum kind {:?}",
        d.kind
    );
    ensure!(
        d.max_tilt_deg.is_finite() && (0. ..=89.).contains(&d.max_tilt_deg),
        "max_tilt_deg must be between 0 and 89 degrees"
    );
    let cos_limit = d.max_tilt_deg.to_radians().cos();
    let (plane, n, plane_w) = d.plane.plane(brep, cos_limit).context("mounting plane")?;
    let (origin, axis_w) = d
        .axis
        .center_on_plane(brep, plane, n, cos_limit)
        .context("primary cylinder")?;
    let (clock, clock_w) = match d.clock {
        Clock::Vector(v) => (unit(v)?, json!({"vector":v})),
        Clock::Axis(s) => {
            let (second, w) = s
                .center_on_plane(brep, plane, n, cos_limit)
                .context("clock cylinder")?;
            ensure!(
                second.distance(origin) > 1e-6,
                "Clock and primary axes meet at the same centre"
            );
            ((second - origin).normalize(), json!({"axis":w}))
        }
    };
    let projected = clock - n * n.dot(clock);
    ensure!(
        projected.length() > 1e-8,
        "Clock vector is parallel to the mounting normal"
    );
    let x = projected.normalize();
    let z = match d.z_side {
        Side::Outward => n,
        Side::Inward => -n,
    };
    let frame = json!({"origin":origin.to_array(),"x":x.to_array(),"z":z.to_array()});
    Ok((
        frame,
        json!({"kind":"plane_axis","max_tilt_deg":d.max_tilt_deg,"plane":plane_w,"axis":axis_w,"clock":clock_w}),
    ))
}

fn placed_selection(local: &Value, world: DMat4) -> Result<Value> {
    let mut result = local.clone();
    let fields = result
        .as_object_mut()
        .context("Invalid selection evidence")?;
    for (key, v) in fields {
        let point = matches!(
            key.as_str(),
            "from_mm" | "hit_mm" | "axis_station_mm" | "plane_intersection_mm"
        );
        let direction = matches!(
            key.as_str(),
            "direction" | "outward" | "expected_outward" | "vector"
        ) || (key == "axis" && v.is_array());
        if point || direction {
            let a: [f64; 3] = serde_json::from_value(v.clone())?;
            let a = DVec3::from(a);
            *v = json!(
                if point {
                    world.transform_point3(a)
                } else {
                    world.transform_vector3(a)
                }
                .to_array()
            );
        } else if v.is_object() {
            *v = placed_selection(v, world)?;
        }
    }
    Ok(result)
}

fn frame_report(frame: DMat4) -> Value {
    json!({"origin_mm":frame.w_axis.truncate().to_array(),"x":frame.x_axis.truncate().to_array(),
           "y":frame.y_axis.truncate().to_array(),"z":frame.z_axis.truncate().to_array()})
}

pub fn report(
    p: &Project,
    m: &Model,
    object: &str,
    name: &str,
    occurrence: Option<&str>,
) -> Result<Value> {
    let (part, pose) = if let Some(path) = occurrence {
        let (def, _, transform) = inspection::occurrence_definition(m, object, path)?;
        (
            def,
            transform.map_or(DMat4::IDENTITY, |t| DMat4::from_cols_array(&t).transpose()),
        )
    } else {
        (object, DMat4::IDENTITY)
    };
    let frame = assemblies::datum(m.datums(part)?, Some(name)).map_err(anyhow::Error::msg)?;
    let mut result = json!({"object":object,"definition":part,"occurrence":occurrence,"name":name,
        "frame_local":frame_report(frame),"frame_world":frame_report(pose*frame)});
    if let Some(e) = m.datum_selections(part)?.get(name) {
        result["selection_local"] = e.clone();
        result["selection_world"] = placed_selection(e, pose)?;
    }
    if let Some(src) = p
        .parts
        .iter()
        .find(|s| s["id"] == part)
        .and_then(|s| s.get("source"))
    {
        result["source"] = src.clone();
    }
    Ok(result)
}
