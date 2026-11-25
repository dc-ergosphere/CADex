//! Quantitative section of the nominal solid interiors in an arbitrary plane.
use crate::{
    integrity,
    profile::{self, Segment},
    project::Model,
};
use anyhow::{Context, Result, ensure};
use cadrum::{DVec2, DVec3, Solid};
use serde_json::{Value, json};
use std::{
    ffi::{c_char, c_void},
    io::Write,
};

mod principal;
pub(crate) use principal::MaterialRegion;
pub use principal::PrincipalCut;

#[repr(C)]
struct Input {
    bytes: *const u8,
    length: usize,
}
#[derive(Clone, Copy)]
#[repr(C)]
struct Event {
    kind: i32,
    scope: usize,
    data: [f64; 6],
}
unsafe extern "C" {
    fn cadex_sections(
        inputs: *const Input,
        count: usize,
        frame: *const f64,
        context: *mut c_void,
        emit: unsafe extern "C" fn(*mut c_void, *const Event),
        failed_scope: *mut usize,
        message: *mut c_char,
        capacity: usize,
    ) -> bool;
}

struct Frame {
    origin: DVec3,
    x: DVec3,
    y: DVec3,
    normal: DVec3,
}
impl Frame {
    fn new(point: [f64; 3], normal: [f64; 3], x_axis: Option<[f64; 3]>) -> Result<Self> {
        for n in point {
            crate::parts::geometric_number(n)?;
        }
        // Scale first so direction magnitude cannot overflow or underflow its norm.
        let unit = |v: DVec3| (v / v.abs().max_element()).try_normalize();
        let normal =
            unit(DVec3::from_array(normal)).context("Expected a finite, nonzero section normal")?;
        let hint = unit(
            x_axis
                .map(DVec3::from_array)
                .unwrap_or(if normal.x.abs() < 0.95 {
                    DVec3::X
                } else {
                    DVec3::Y
                }),
        )
        .context("Expected a finite, nonzero section X axis")?;
        let cross = normal.cross(hint);
        ensure!(
            cross.length() > 1e-12,
            "Section X axis must have a component in the plane"
        );
        let y = cross.normalize();
        Ok(Self {
            origin: normal * normal.dot(DVec3::from_array(point)),
            x: y.cross(normal),
            y,
            normal,
        })
    }
}

pub(crate) struct Body {
    pub(crate) path: String,
    pub(crate) part: String,
    index: usize,
    pub(crate) solid: Solid,
}

pub(crate) fn bodies(model: &Model, object: &str) -> Result<Vec<Body>> {
    let root = model.shape(object)?;
    let mut result = Vec::new();
    if let Ok(leaves) = model.leaves(object) {
        for leaf in leaves {
            let placed = model
                .shape(&leaf.reference)?
                .transformed(leaf.transform)
                .map_err(anyhow::Error::msg)?;
            for (index, solid) in placed.0.into_iter().enumerate() {
                result.push(Body {
                    path: leaf.path.clone(),
                    part: leaf.reference.clone(),
                    index,
                    solid,
                });
            }
        }
    } else {
        for (index, solid) in root.0.iter().cloned().enumerate() {
            result.push(Body {
                path: object.into(),
                part: object.into(),
                index,
                solid,
            });
        }
    }
    result.sort_by(|a, b| (&a.path, a.index).cmp(&(&b.path, b.index)));
    Ok(result)
}

#[derive(Default)]
struct Contour {
    outer: bool,
    area: f64,
    perimeter: f64,
    circle: Option<(DVec2, f64)>,
    segments: Vec<Segment>,
    faceted: usize,
}
impl Contour {
    fn drawn_area(&self) -> f64 {
        if let Some((_, r)) = self.circle {
            return std::f64::consts::PI * r * r;
        }
        self.segments.first().map_or(0., |s| {
            self.segments
                .iter()
                .map(|e| e.signed_area(s.from))
                .sum::<f64>()
                .abs()
        })
    }
    fn validate(&self, tolerance: f64, chord: f64) -> Result<()> {
        ensure!(
            self.area.is_finite() && self.area > 0. && self.perimeter > 0.,
            "Invalid native section wire properties"
        );
        if self.circle.is_some() {
            ensure!(
                self.segments.is_empty(),
                "Full circle shares a wire with other edges"
            );
        } else {
            ensure!(!self.segments.is_empty(), "Empty section boundary");
            for (a, b) in self
                .segments
                .iter()
                .zip(self.segments.iter().cycle().skip(1))
            {
                ensure!(
                    a.to.distance(b.from) <= tolerance,
                    "Open section boundary (gap {} mm)",
                    a.to.distance(b.from)
                );
            }
        }
        ensure!(
            (self.drawn_area() - self.area).abs()
                <= 1e-7 + 2. * (chord + tolerance) * self.perimeter,
            "DXF contour area disagrees with the native wire"
        );
        Ok(())
    }
    fn json(&self) -> Value {
        let curve = if let Some((center, r)) = self.circle {
            json!({"type":"circle","center":center.to_array(),"radius":r})
        } else {
            json!({"type":"closed_polyline","vertices":self.segments.iter()
                .map(|s|[s.from.x,s.from.y,s.bulge]).collect::<Vec<_>>()})
        };
        json!({"role":if self.outer {"outer"}else{"hole"},"area_mm2":self.area,
            "perimeter_mm":self.perimeter,"linearized_edges":self.faceted,"geometry":curve})
    }
}
struct Region {
    area: f64,
    center: [f64; 2],
    loops: Vec<Contour>,
}
#[derive(Default)]
struct Cut {
    boundary: f64,
    contact: bool,
    tolerance: f64,
    regions: Vec<Region>,
}
impl Cut {
    fn area(&self) -> f64 {
        self.regions
            .iter()
            .map(|r| r.area)
            .fold(0., |total, area| total + area)
    }
    fn current_loop(&mut self) -> Result<&mut Contour> {
        self.regions
            .last_mut()
            .and_then(|r| r.loops.last_mut())
            .context("Native section edge outside a wire")
    }
    fn record(&mut self, event: Event) -> Result<()> {
        let d = event.data;
        ensure!(
            d.iter().all(|n| n.is_finite()),
            "Nonfinite section measurement"
        );
        match event.kind {
            0 => {
                self.boundary = d[0];
                self.contact = d[1] != 0.;
                self.tolerance = d[2];
            }
            1 => self.regions.push(Region {
                area: d[0],
                center: [d[1], d[2]],
                loops: vec![],
            }),
            2 => self
                .regions
                .last_mut()
                .context("Native section wire outside a region")?
                .loops
                .push(Contour {
                    outer: d[0] != 0.,
                    area: d[1],
                    perimeter: d[2],
                    ..Default::default()
                }),
            3 => self.current_loop()?.segments.push(Segment {
                from: DVec2::new(d[0], d[1]),
                to: DVec2::new(d[2], d[3]),
                bulge: d[4],
            }),
            4 => {
                let wire = self.current_loop()?;
                ensure!(
                    wire.circle.is_none() && d[2] > 0.,
                    "Invalid full circular section edge"
                );
                wire.circle = Some((DVec2::new(d[0], d[1]), d[2]));
            }
            5 => self.current_loop()?.faceted += 1,
            _ => anyhow::bail!("Unknown native section event"),
        }
        Ok(())
    }
    fn finish(&mut self, chord: f64, tolerance: f64) -> Result<()> {
        for region in &mut self.regions {
            ensure!(
                region.loops.iter().filter(|l| l.outer).count() == 1,
                "Expected one outer wire in section region"
            );
            let mut area = 0.;
            let mut perimeter = 0.;
            for wire in &region.loops {
                wire.validate(tolerance, chord)?;
                area += if wire.outer { wire.area } else { -wire.area };
                perimeter += wire.perimeter;
            }
            ensure!(
                (region.area - area).abs() <= 1e-7 + 2. * tolerance * perimeter,
                "Native section region area disagrees with its outer and hole wires"
            );
            region.loops.sort_by(|a, b| {
                b.outer
                    .cmp(&a.outer)
                    .then_with(|| b.area.total_cmp(&a.area))
            });
        }
        self.regions.sort_by(|a, b| {
            a.center[0]
                .total_cmp(&b.center[0])
                .then_with(|| a.center[1].total_cmp(&b.center[1]))
        });
        Ok(())
    }
    fn json(&self) -> Value {
        let loops = self.regions.iter().flat_map(|r| &r.loops);
        let dxf_area: f64 = loops
            .clone()
            .map(|l| {
                if l.outer {
                    l.drawn_area()
                } else {
                    -l.drawn_area()
                }
            })
            .fold(0., |total, area| total + area);
        let regions: Vec<_> = self
            .regions
            .iter()
            .map(|region| {
                json!({
                    "area_mm2": region.area,
                    "centroid_uv_mm": region.center,
                    "loops": region.loops.iter().map(Contour::json).collect::<Vec<_>>(),
                })
            })
            .collect();
        json!({
            "area_mm2": self.area(),
            "dxf_area_mm2": dxf_area,
            "loops": loops.clone().count(),
            "linearized_edges": loops.map(|wire| wire.faceted).sum::<usize>(),
            "regions": regions,
        })
    }
}

fn native(bodies: &[Body], frame: &Frame, chord: f64) -> Result<Vec<Cut>> {
    let mut low = DVec2::splat(f64::INFINITY);
    let mut high = -low;
    let mut buffers = Vec::with_capacity(bodies.len());
    for body in bodies {
        // Use analytical, non-triangulated extents for the finite clipping face.
        let bytes = integrity::brep(&body.solid)?;
        let [a, b] = integrity::optimal_bounds_from_brep(&bytes)?;
        let mut near = f64::INFINITY;
        let mut far = f64::NEG_INFINITY;
        for x in [a.x, b.x] {
            for y in [a.y, b.y] {
                for z in [a.z, b.z] {
                    let delta = DVec3::new(x, y, z) - frame.origin;
                    let dist = delta.dot(frame.normal);
                    near = near.min(dist);
                    far = far.max(dist);
                    let uv = DVec2::new(delta.dot(frame.x), delta.dot(frame.y));
                    low = low.min(uv);
                    high = high.max(uv);
                }
            }
        }
        buffers.push(if near > 1e-6 || far < -1e-6 {
            vec![]
        } else {
            bytes
        });
    }
    let pad = 1. + (high - low).max_element() * 1e-6;
    let mut f = Vec::from(frame.origin.to_array());
    f.extend(frame.x.to_array());
    f.extend(frame.normal.to_array());
    f.extend([low.x - pad, high.x + pad, low.y - pad, high.y + pad, chord]);
    let inputs: Vec<_> = buffers
        .iter()
        .map(|b| Input {
            bytes: b.as_ptr(),
            length: b.len(),
        })
        .collect();
    unsafe extern "C" fn append(context: *mut c_void, item: *const Event) {
        // The caller owns this vector exclusively for the entire synchronous operation.
        unsafe {
            (&mut *context.cast::<Vec<Event>>()).push(*item);
        }
    }
    let mut events = Vec::<Event>::new();
    let mut failure = bodies.len();
    let mut error = [0 as c_char; 512];
    // The input byte vectors, frame, callback target and diagnostic buffers
    // remain live until the native call returns. No pointers are retained.
    let ok = unsafe {
        cadex_sections(
            inputs.as_ptr(),
            inputs.len(),
            f.as_ptr(),
            (&mut events as *mut Vec<Event>).cast(),
            append,
            &mut failure,
            error.as_mut_ptr(),
            error.len(),
        )
    };
    integrity::native_result(ok, &error).with_context(|| {
        format!(
            "Section of {}",
            bodies.get(failure).map_or("union", |b| b.path.as_str())
        )
    })?;
    let mut cuts: Vec<_> = (0..=bodies.len()).map(|_| Cut::default()).collect();
    for event in events {
        cuts.get_mut(event.scope)
            .context("Invalid section scope")?
            .record(event)?;
    }
    let union_tolerance = cuts.iter().map(|c| c.tolerance).fold(1e-7, f64::max);
    cuts.last_mut()
        .context("Missing combined section")?
        .tolerance = union_tolerance;
    for (index, cut) in cuts.iter_mut().enumerate() {
        let scope = bodies.get(index).map_or("union", |body| body.path.as_str());
        cut.finish(chord, 2. * cut.tolerance.max(1e-7))
            .with_context(|| format!("Section boundary of {scope}"))?;
    }
    Ok(cuts)
}

pub fn inspect(
    model: &Model,
    object: &str,
    point: [f64; 3],
    normal: [f64; 3],
    x_axis: Option<[f64; 3]>,
    chord: f64,
    dxf: Option<&mut dyn Write>,
) -> Result<Value> {
    ensure!(
        chord.is_finite() && chord >= 1e-7,
        "Expected chord tolerance of at least 0.0000001 mm"
    );
    let frame = Frame::new(point, normal, x_axis)?;
    let bodies = bodies(model, object)?;
    ensure!(!bodies.is_empty(), "No solids to section");
    let mut cuts = native(&bodies, &frame, chord)?;
    let union = cuts.pop().context("Missing combined section")?;
    let sum = cuts.iter().map(Cut::area).sum::<f64>();
    let area = union.area();
    ensure!(
        area <= sum + 1e-6 + sum * 1e-8,
        "Combined section area exceeds sum of individual cuts"
    );
    if let Some(writer) = dxf {
        let wires = union.regions.iter().flat_map(|r| r.loops.iter());
        profile::cut_dxf(
            wires.clone().filter_map(|w| w.circle),
            wires
                .filter(|w| w.circle.is_none())
                .map(|w| w.segments.as_slice()),
            writer,
        )?;
    }
    let mut occurrences = vec![];
    for (body, cut) in bodies.iter().zip(cuts) {
        let mut item = cut.json();
        item["occurrence"] = json!(body.path);
        item["part"] = json!(body.part);
        item["solid_index"] = json!(body.index);
        item["coplanar_boundary_area_mm2"] = json!(cut.boundary);
        item["status"] = json!(if cut.area() > 0. {
            if cut.boundary > 0. {
                "cut_and_coplanar"
            } else {
                "cut"
            }
        } else if cut.boundary > 0. {
            "coplanar_boundary"
        } else if cut.contact {
            "touching"
        } else {
            "empty"
        });
        occurrences.push(item);
    }
    Ok(json!({
        "object": object,
        "units": "mm",
        "scale": 1,
        "point_mm": point,
        "origin_mm": frame.origin.to_array(),
        "normal": frame.normal.to_array(),
        "x_axis": frame.x.to_array(),
        "y_axis": frame.y.to_array(),
        "chord_tolerance_mm": chord,
        "policy": "union_of_solid_interiors",
        "occurrences": occurrences,
        "sum_occurrence_area_mm2": sum,
        "overlap_area_mm2": (sum - area).max(0.),
        "union": union.json(),
    }))
}
