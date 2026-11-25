//! Square-cut, constant-wall round tube with straight runs and tangent circular bends.
//! All vector quantities are expressed in the tube definition frame.
use crate::parts::{geometric_number, geometric_value};
use crate::project::{Model, Project, drawing_number, evaluated_spec, id};
use anyhow::{Context, Result, ensure};
use cadrum::{DVec3, Edge, Solid};
use serde_json::{Value, json};
use std::io::Write;

const MIN_LENGTH: f64 = 1e-5;
const MAX_STATIONS: usize = 64;
const ROLL_CONVENTION: &str = "First bend zero. Positive right-hand rotation about the forward incoming tangent from the previous oriented normal to the current normal. Coplanar reversal +180 degrees.";

#[derive(Clone, Copy)]
struct Bend {
    center: DVec3,
    normal: DVec3,
    radius: f64,
    angle: f64,
    roll: f64,
}

struct Span {
    from: DVec3,
    to: DVec3,
    tangent: DVec3,
    next_tangent: DVec3,
    bend: Option<Bend>,
}

impl Span {
    fn length(&self) -> f64 {
        match self.bend {
            None => self.from.distance(self.to),
            Some(b) => b.radius * b.angle,
        }
    }

    fn solid(&self, radius: f64) -> Result<Solid> {
        Ok(match self.bend {
            None => Solid::cylinder(radius, self.to - self.from).translate(self.from),
            Some(b) => {
                let rim = Edge::circle(radius, self.tangent)?.translate(self.from);
                Solid::revolve([&rim], b.center, b.normal, b.angle)?
            }
        })
    }
}

struct Route {
    diameter: f64,
    wall: f64,
    spans: Vec<Span>,
}

impl Route {
    fn parse(f: &Value, params: &Value) -> Result<Self> {
        let diameter = geometric_value(&f["outer_diameter"], params).context("outer_diameter")?;
        let wall = geometric_value(&f["wall"], params).context("wall")?;
        ensure!(
            wall > MIN_LENGTH && diameter / 2. - wall > MIN_LENGTH,
            "Tube wall and inner radius must exceed {MIN_LENGTH} mm"
        );
        let stations = f["stations"]
            .as_array()
            .context("Expected a stations array")?;
        ensure!(
            (2..=MAX_STATIONS).contains(&stations.len()),
            "Expected 2 to {MAX_STATIONS} tube stations"
        );
        let radii = f["bend_radii"]
            .as_array()
            .context("Expected a bend_radii array")?;
        ensure!(
            radii.len() + 2 == stations.len(),
            "Specify one centreline bend radius per interior station"
        );
        let points: Vec<_> = stations
            .iter()
            .map(|s| -> Result<DVec3> {
                let v = s.as_array().context("Expected an XYZ station")?;
                ensure!(v.len() == 3, "Each station requires three coordinates");
                Ok(DVec3::new(
                    geometric_value(&v[0], params)?,
                    geometric_value(&v[1], params)?,
                    geometric_value(&v[2], params)?,
                ))
            })
            .collect::<Result<_>>()?;
        let mut dirs = Vec::new();
        for (i, ab) in points.windows(2).enumerate() {
            let d = ab[1] - ab[0];
            ensure!(
                d.length() > MIN_LENGTH,
                "Duplicate or unresolved tube stations {} and {}",
                i + 1,
                i + 2
            );
            dirs.push(d.normalize());
        }
        let mut spans = Vec::new();
        let mut from = points[0];
        let mut last_normal: Option<DVec3> = None;
        for (i, &incoming) in dirs.iter().enumerate() {
            let station = points[i + 1];
            let (end, arc) = if let Some(&outgoing) = dirs.get(i + 1) {
                let radius = geometric_value(&radii[i], params)
                    .with_context(|| format!("Bend radius at station {}", i + 2))?;
                ensure!(
                    radius - diameter / 2. > MIN_LENGTH,
                    "Bend radius at station {} must exceed the outer tube radius",
                    i + 2
                );
                let cross = incoming.cross(outgoing);
                let angle = cross.length().atan2(incoming.dot(outgoing));
                ensure!(
                    angle > 1e-6 && std::f64::consts::PI - angle > 1e-6,
                    "Station {} is collinear or backtracks; each interior station must define a bend plane",
                    i + 2
                );
                ensure!(
                    2. * radius * (angle / 4.).sin().powi(2) > 1e-7,
                    "Bend arc at station {} is indistinguishable from its chord at kernel tolerance",
                    i + 2
                );
                let normal = cross.normalize();
                let setback = radius * (angle / 2.).tan();
                let start = station - incoming * setback;
                let end = station + outgoing * setback;
                let center = start + normal.cross(incoming) * radius;
                for p in [start, end, center] {
                    for c in p.to_array() {
                        geometric_number(c)?;
                    }
                }
                let roll = last_normal.map_or(0., |n| {
                    let s = incoming.dot(n.cross(normal));
                    let c = n.dot(normal);
                    if s.abs() < 1e-14 && c < 0. {
                        std::f64::consts::PI
                    } else {
                        s.atan2(c)
                    }
                });
                last_normal = Some(normal);
                (
                    start,
                    Some(Span {
                        from: start,
                        to: end,
                        tangent: incoming,
                        next_tangent: outgoing,
                        bend: Some(Bend {
                            center,
                            normal,
                            radius,
                            angle,
                            roll,
                        }),
                    }),
                )
            } else {
                (station, None)
            };
            ensure!(
                (end - from).dot(incoming) > MIN_LENGTH,
                "Insufficient straight tangent between stations {} and {} after bend setbacks",
                i + 1,
                i + 2
            );
            spans.push(Span {
                from,
                to: end,
                tangent: incoming,
                next_tangent: incoming,
                bend: None,
            });
            if let Some(arc) = arc {
                from = arc.to;
                spans.push(arc);
            }
        }
        Ok(Self {
            diameter,
            wall,
            spans,
        })
    }

    fn form(&self) -> Result<Solid> {
        // Check the filled outer envelopes. Two distant portions of the wall can
        // interpenetrate even when their nominal centreline curves never meet.
        let outer: Vec<_> = self
            .spans
            .iter()
            .map(|s| s.solid(self.diameter / 2.))
            .collect::<Result<_>>()?;
        let boxes: Vec<_> = outer.iter().map(Solid::bounding_box).collect();
        for j in 2..outer.len() {
            for i in 0..j - 1 {
                let ([al, ah], [bl, bh]) = (boxes[i], boxes[j]);
                if (ah + MIN_LENGTH).cmplt(bl).any() || (bh + MIN_LENGTH).cmplt(al).any() {
                    continue;
                }
                ensure!(
                    crate::integrity::clearance(&outer[i], &outer[j])?.0 > MIN_LENGTH,
                    "Nonadjacent tube spans {} and {} intersect, touch or are within {MIN_LENGTH} mm",
                    i + 1,
                    j + 1
                );
            }
        }
        // A single continuous spine gives both skins common tangent joins. This
        // avoids Boolean unions of annular caps and their independent seam vertices.
        let spine = self
            .spans
            .iter()
            .map(|s| match s.bend {
                Some(b) => {
                    let middle = b.center
                        + cadrum::DQuat::from_axis_angle(b.normal, b.angle / 2.)
                            * (s.from - b.center);
                    Edge::arc_3pts(s.from, middle, s.to)
                }
                None => Edge::line(s.from, s.to),
            })
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let start = &self.spans[0];
        let sweep = |r| -> Result<Solid> {
            let rim = Edge::circle(r, start.tangent)?.translate(start.from);
            Ok(Solid::sweep(
                [&rim],
                &spine,
                cadrum::ProfileOrient::Torsion,
            )?)
        };
        let outside = sweep(self.diameter / 2.)?;
        let bore = sweep(self.diameter / 2. - self.wall)?;
        Ok((&outside - &bore).build()?)
    }
}

pub fn build(f: &Value, params: &Value) -> Result<Solid> {
    Route::parse(f, params)?.form()
}

/// One part's nominal bending setup. No machine-dependent material allowance.
pub fn part_schedule(p: &Project, spec: &Value, quantity: u64) -> Result<Value> {
    let name = id(spec)?;
    let stock = &spec["features"][0];
    ensure!(stock["op"] == "bent_tube", "{name} has no bent_tube blank");
    let tube = Route::parse(stock, &spec["parameters"])?;
    let sheet = p.drawings.iter().find(|s| s["ref"] == name);
    let mark = drawing_number(
        sheet.and_then(|s| s.get("number")),
        &spec["parameters"],
        name,
    )?;
    let mut station = 0.;
    let mut straight = 0.;
    let mut arc = 0.;
    let mut ops = Vec::new();
    for (i, s) in tube.spans.iter().enumerate() {
        let length = s.length();
        let mut op = json!({"sequence":i+1,"from_mm":s.from.to_array(),"to_mm":s.to.to_array(),
            "tangent_in":s.tangent.to_array(),"tangent_out":s.next_tangent.to_array(),
            "developed_start_mm":station,"developed_end_mm":station+length,"length_mm":length});
        if let Some(b) = s.bend {
            arc += length;
            op["kind"] = json!("bend");
            op["center_mm"] = json!(b.center.to_array());
            op["plane_normal"] = json!(b.normal.to_array());
            op["centerline_radius_mm"] = json!(b.radius);
            op["bend_deg"] = json!(b.angle.to_degrees());
            op["roll_deg"] = json!(b.roll.to_degrees());
        } else {
            straight += length;
            op["kind"] = json!("straight");
        }
        ops.push(op);
        station += length;
    }
    Ok(
        json!({"ref":name,"feature":stock["id"],"mark":mark,"quantity":quantity,
        "coordinate_frame":"part_definition","roll_convention":ROLL_CONVENTION,
        "material":spec["material_id"].as_str().and_then(|m|p.materials.get(m)).map(|m|&m.name),
        "outer_diameter_mm":tube.diameter,"wall_mm":tube.wall,"straight_length_mm":straight,
        "bend_length_mm":arc,"stock_length_mm":station,"total_stock_mm":station*quantity as f64,"operations":ops}),
    )
}

pub fn schedule(p: &Project, m: &Model, object: &str) -> Result<Vec<Value>> {
    let mut rows = Vec::new();
    for (name, quantity) in crate::purchasing::Order::for_object(m, object)?.quantities {
        if m.purchases().contains_key(name) {
            continue;
        }
        if let Some(part) = p
            .parts
            .iter()
            .find(|s| s["id"] == name && s["features"][0]["op"] == "bent_tube")
        {
            rows.push(part_schedule(
                p,
                &evaluated_spec(p, part)?,
                quantity as u64,
            )?);
        }
    }
    Ok(rows)
}

/// Show installed bend planes without changing the fabrication coordinates of the blank.
pub fn installed_frames(p: &Project, m: &Model, object: &str) -> Result<Vec<Value>> {
    let order = crate::purchasing::Order::for_object(m, object)?;
    let mut frames = Vec::new();
    if p.assemblies.iter().any(|a| a["id"] == object) {
        for occ in m.leaves(object)? {
            let name = order.reference_at(&occ.path)?;
            if name != occ.reference || m.purchases().contains_key(name) {
                continue;
            }
            let Some(part) = p
                .parts
                .iter()
                .find(|s| s["id"] == name && s["features"][0]["op"] == "bent_tube")
            else {
                continue;
            };
            let spec = evaluated_spec(p, part)?;
            let route = Route::parse(&spec["features"][0], &spec["parameters"])?;
            let pose = cadrum::DMat4::from_cols_array(&occ.transform).transpose();
            let planes: Vec<_> = route
                .spans
                .iter()
                .enumerate()
                .filter_map(|(i, s)| {
                    s.bend.map(|b| {
                        json!({
                "sequence":i+1,"normal_world":pose.transform_vector3(b.normal).to_array(),
                "forward_tangent_world":pose.transform_vector3(s.tangent).to_array()})
                    })
                })
                .collect();
            frames.push(
                json!({"path":occ.path,"ref":name,"part_to_world_row_major":occ.transform,
                "bend_planes":planes}),
            );
        }
    }
    Ok(frames)
}

/// Each row retains its part mark, order quantity, total cut length and developed stations.
pub fn write_csv(rows: &[Value], out: impl Write) -> Result<()> {
    let common = [
        "ref",
        "feature",
        "mark",
        "quantity",
        "material",
        "outer_diameter_mm",
        "wall_mm",
        "stock_length_mm",
        "total_stock_mm",
    ];
    let op_fields = [
        "sequence",
        "kind",
        "developed_start_mm",
        "developed_end_mm",
        "length_mm",
        "centerline_radius_mm",
        "bend_deg",
        "roll_deg",
        "plane_normal",
        "from_mm",
        "to_mm",
        "center_mm",
        "tangent_in",
        "tangent_out",
    ];
    let mut csv = csv::Writer::from_writer(out);
    csv.write_record(common.iter().chain(&op_fields))?;
    for row in rows {
        for op in row["operations"]
            .as_array()
            .context("Missing tube operations")?
        {
            let cells = common
                .iter()
                .map(|k| &row[*k])
                .chain(op_fields.iter().map(|k| &op[*k]))
                .map(|v| match v {
                    Value::String(x) => x.clone(),
                    Value::Null => String::new(),
                    _ => v.to_string(),
                });
            csv.write_record(cells)?;
        }
    }
    csv.flush()?;
    Ok(())
}
