//! Rigid motion driven by bounded assembly parameters. Joint frames are the
//! installed native frames; geometry in the viewer is already in world space.
use crate::{
    assemblies::JointKind,
    installed_joint,
    project::{Model, Project, evaluated_spec},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Serialize)]
pub(crate) struct Report {
    pub(crate) controls: Vec<Control>,
    pub(crate) joints: Vec<Joint>,
    rest: BTreeMap<String, [f64; 16]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tracks: Option<TrackTable>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct TrackTable {
    control: String,
    positions: Vec<f64>,
    tracks: Vec<Track>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Track {
    path: String,
    pivot: [f64; 3],
    poses: Vec<[f64; 7]>,
}

fn tracked(path: &str, prefix: &str) -> bool {
    path == prefix
        || path
            .strip_prefix(prefix)
            .is_some_and(|tail| tail.starts_with('/'))
}

impl TrackTable {
    fn validate(
        &mut self,
        controls: &BTreeMap<String, Control>,
        joints: &[Joint],
        leaves: &[crate::assemblies::Occurrence],
    ) -> Result<()> {
        let c = controls
            .get(&self.control)
            .with_context(|| format!("Unknown motion_tracks control {}", self.control))?;
        let p = &self.positions;
        ensure!(
            p.len() >= 2
                && p.windows(2).all(|w| w[0] < w[1])
                && p[0] <= c.min
                && p[p.len() - 1] >= c.max,
            "motion_tracks positions must increase and cover the control range"
        );
        let home = p
            .iter()
            .position(|&v| v == c.value)
            .context("motion_tracks needs a sample at the authored control value")?;
        ensure!(
            !self.tracks.is_empty(),
            "motion_tracks needs at least one path"
        );
        let mut seen = BTreeSet::new();
        for track in &self.tracks {
            let path = track.path.as_str();
            ensure!(
                seen.insert(path) && leaves.iter().any(|leaf| tracked(&leaf.path, path)),
                "Unknown or duplicate motion_tracks path {path}"
            );
            ensure!(
                track.poses.len() == p.len(),
                "motion_tracks {path} needs a pose for every position"
            );
            for (i, pose) in track.poses.iter().enumerate() {
                let norm_sq: f64 = pose[3..].iter().map(|q| q * q).sum();
                ensure!(
                    (norm_sq - 1.).abs() <= 1e-5,
                    "motion_tracks {path} sample {i} needs a unit quaternion"
                );
            }
            let h = &track.poses[home];
            ensure!(
                h[..6].iter().all(|n| n.abs() <= 1e-7),
                "motion_tracks {path} needs an identity delta at the authored control value"
            );
            ensure!(
                !joints
                    .iter()
                    .any(|j| j.terms.iter().any(|t| t.control != self.control)
                        && j.leaves.iter().any(|leaf| tracked(leaf, path))),
                "motion_tracks {path} overlaps a joint driven by another control"
            );
        }
        // A more specific track overrides the motion of its enclosing assembly.
        self.tracks
            .sort_by_key(|track| track.path.matches('/').count());
        Ok(())
    }
}

#[derive(Serialize)]
pub(crate) struct Control {
    pub(crate) id: String,
    label: String,
    unit: &'static str,
    pub(crate) value: f64,
    pub(crate) min: f64,
    pub(crate) max: f64,
}

#[derive(Serialize)]
pub(crate) struct Term {
    pub(crate) control: String,
    pub(crate) scale: f64,
}

#[derive(Serialize)]
pub(crate) struct Joint {
    pub(crate) path: String,
    kind: &'static str,
    axis: [f64; 3],
    origin: [f64; 3],
    pub(crate) leaves: Vec<String>,
    pub(crate) terms: Vec<Term>,
    #[serde(skip)]
    pub(crate) home: f64,
    #[serde(skip)]
    pub(crate) limits: Option<[f64; 2]>,
}

fn expression(v: &Value) -> &Value {
    v.get("expr").unwrap_or(v)
}

fn variable(owner: &Value, name: &str) -> String {
    if owner["parameters"].get(name).is_some() {
        format!("{}/{}", owner["id"].as_str().unwrap(), name)
    } else {
        name.to_string()
    }
}

fn names(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|s| s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_'))
}

// Conservatively freeze any parameter used outside a joint coordinate, even
// when a project uses classic bare-string dimensions instead of expr objects.
fn fixed_uses(v: &Value, owner: &Value, excluded: &mut BTreeSet<String>) {
    match v {
        Value::String(s) => excluded.extend(names(s).map(|n| variable(owner, n))),
        Value::Array(a) => {
            for item in a {
                fixed_uses(item, owner, excluded);
            }
        }
        Value::Object(o) => {
            for item in o.values() {
                fixed_uses(item, owner, excluded);
            }
        }
        _ => {}
    }
}

fn fixed_definition_uses(def: &Value, excluded: &mut BTreeSet<String>) {
    for (k, v) in def.as_object().unwrap() {
        if k == "instances" {
            for i in v.as_array().into_iter().flatten() {
                for (key, field) in i.as_object().unwrap() {
                    if key != "mate" {
                        fixed_uses(field, def, excluded);
                        continue;
                    }
                    for (key, field) in field.as_object().into_iter().flatten() {
                        if key == "joint" {
                            fixed_uses(&field["limits"], def, excluded);
                        } else {
                            fixed_uses(field, def, excluded);
                        }
                    }
                }
            }
        } else if k != "motion_tracks" {
            fixed_uses(v, def, excluded);
        }
    }
}

// A signed product or quotient of numeric literals and names is affine in a
// parameter appearing exactly once in its numerator; other forms stay static.
fn multiplier(expr: &Value, params: &Value, driver: &str) -> Option<f64> {
    let s = expr.as_str()?;
    let mut rest = s;
    let mut divisor = false;
    let mut found = false;
    let mut scale = 1.0;
    loop {
        let end = rest.find(['*', '/']).unwrap_or(rest.len());
        let token = rest[..end].trim();
        let (sign, name) = match token.as_bytes().first() {
            Some(b'-') => (-1., token[1..].trim()),
            Some(b'+') => (1., token[1..].trim()),
            _ => (1., token),
        };
        let val = if name == driver {
            if found || divisor {
                return None;
            }
            found = true;
            1.
        } else if let Ok(n) = name.parse::<f64>() {
            n
        } else {
            params.get(name)?.as_f64()?
        };
        if divisor {
            scale /= sign * val
        } else {
            scale *= sign * val
        }
        if end == rest.len() {
            break;
        }
        divisor = rest.as_bytes()[end] == b'/';
        rest = &rest[end + 1..];
    }
    (found && scale.is_finite() && scale != 0.).then_some(scale)
}

pub(crate) fn report(project: &Project, model: &Model, root: &str) -> Result<Option<Report>> {
    let Ok(leaves) = model.leaves(root) else {
        return Ok(None);
    };
    let defs: BTreeMap<_, _> = project
        .assemblies
        .iter()
        .map(|d| (d["id"].as_str().unwrap(), d))
        .collect();
    let mut tracks: Option<TrackTable> = defs[root]
        .get("motion_tracks")
        .map(|v| serde_json::from_value(v.clone()).context("Invalid motion_tracks"))
        .transpose()?;
    let mut pending = vec![(root, String::new())];
    let mut evals = BTreeMap::new();
    let mut rows = Vec::new();
    let mut controls = BTreeMap::<String, Control>::new();
    let mut excluded = BTreeSet::new();
    while let Some((id, prefix)) = pending.pop() {
        let def = defs[id];
        let eval = match evals.entry(id) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert(evaluated_spec(project, def)?)
            }
        };
        for (i, instance) in def["instances"].as_array().unwrap().iter().enumerate() {
            let path = format!("{prefix}{}", instance["id"].as_str().unwrap());
            let reference = instance["ref"].as_str().unwrap();
            if defs.contains_key(reference) {
                pending.push((reference, format!("{path}/")));
            }
            let joint = &instance["mate"]["joint"];
            if joint.is_null() {
                continue;
            }
            let e = &eval["instances"][i]["mate"]["joint"];
            let pos = expression(&joint["position"]);
            let kind = joint["kind"].as_str().context("Missing joint kind")?;
            let params = &eval["parameters"];
            let current = crate::parts::value(&e["position"], params)?;
            let limits = e["limits"]
                .as_array()
                .map(|l| -> Result<[f64; 2]> {
                    Ok([
                        crate::parts::value(&l[0], params)?,
                        crate::parts::value(&l[1], params)?,
                    ])
                })
                .transpose()?;
            if let (Some(name), Some([min, max])) = (pos.as_str().map(str::trim), limits) {
                let source = def["parameters"]
                    .get(name)
                    .or_else(|| project.parameters.get(name));
                if source.is_some_and(Value::is_number) && min < max {
                    let key = variable(def, name);
                    let unit = if kind == "slider" { "mm" } else { "deg" };
                    let c = controls.entry(key.clone()).or_insert_with(|| Control {
                        id: key.clone(),
                        label: name.to_owned(),
                        unit,
                        value: current,
                        min,
                        max,
                    });
                    c.min = c.min.max(min);
                    c.max = c.max.min(max);
                    if c.unit != unit || c.min >= c.max {
                        excluded.insert(key);
                    }
                }
            }
            rows.push((path, id, pos, kind, current, limits));
        }
    }
    if controls.is_empty() {
        ensure!(
            tracks.is_none(),
            "motion_tracks requires a bounded joint control"
        );
        return Ok(None);
    }
    for v in project.parameters.values() {
        fixed_uses(v, &Value::Null, &mut excluded);
    }
    for def in project.parts.iter().chain(&project.assemblies) {
        fixed_definition_uses(def, &mut excluded);
    }
    controls.retain(|k, _| !excluded.contains(k));
    let mut joints = Vec::new();
    for (path, id, pos, kind, current, limits) in rows {
        let Some(expr) = pos.as_str() else { continue };
        let used: BTreeMap<_, _> = names(expr)
            .map(|name| (variable(defs[id], name), name))
            .filter(|(k, _)| controls.contains_key(k))
            .collect();
        if used.is_empty() {
            continue;
        }
        if used.len() != 1 {
            excluded.extend(used.into_keys());
            continue;
        }
        let (key, name) = used.into_iter().next().unwrap();
        let Some(scale) = multiplier(pos, &evals[id]["parameters"], name) else {
            excluded.insert(key);
            continue;
        };
        let c = &controls[&key];
        // Check native evaluation at both extrema too: even a linear formula
        // such as x*large/large can overflow at an intermediate operation.
        let mut input = evals[id]["parameters"].clone();
        let supported = [c.min, c.max].into_iter().all(|p| {
            input[name] = Value::from(p);
            let delta = (p - c.value) * scale;
            delta.is_finite()
                && crate::parts::value(pos, &input).is_ok_and(|actual| {
                    (current + delta).is_finite()
                        && limits.is_none_or(|[lo, hi]| (lo..=hi).contains(&actual))
                })
        });
        if !supported {
            excluded.insert(key);
            continue;
        }
        let ty = if kind == "slider" {
            JointKind::Slider
        } else {
            JointKind::Revolute
        };
        let (j, prefix) =
            installed_joint::resolve(project, model, root, &path, [current, current], ty)?;
        let moving = leaves
            .iter()
            .filter(|l| installed_joint::moves(&j, &prefix, &l.path))
            .map(|l| l.path.clone())
            .collect();
        joints.push(Joint {
            path,
            home: current,
            limits,
            kind: if kind == "slider" {
                "slider"
            } else {
                "revolute"
            },
            origin: j.origin.to_array(),
            axis: j.axis.to_array(),
            leaves: moving,
            terms: vec![Term {
                control: key,
                scale,
            }],
        });
    }
    controls.retain(|k, _| !excluded.contains(k));
    joints.retain(|j| controls.contains_key(&j.terms[0].control));
    if joints.is_empty() {
        ensure!(
            tracks.is_none(),
            "motion_tracks requires an enabled joint control"
        );
        return Ok(None);
    }
    // A parent joint's moving set contains its follower's entire moving set
    // plus the follower's fixed target. Disjoint sets commute per occurrence.
    joints.sort_by_key(|j| std::cmp::Reverse(j.leaves.len()));
    if let Some(t) = &mut tracks {
        t.validate(&controls, &joints, leaves)?;
    }
    Ok(Some(Report {
        tracks,
        controls: controls.into_values().collect(),
        joints,
        rest: leaves
            .iter()
            .map(|l| (l.path.clone(), l.transform))
            .collect(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixture() -> Project {
        serde_json::from_value(json!({
            "format":"cadex/1","units":"mm", "parameters":{"travel":3,"lead":2},
            "parts":[{"id":"block","features":[{"id":"blank","op":"box","size":[2,3,4]}]}],
            "assemblies":[{"id":"fixture","instances":[
                {"id":"fixed","ref":"block"},
                {"id":"moving","ref":"block","mate":{"to":"fixed","joint":{"kind":"slider","position":{"expr":"travel"},"limits":[0,8]}}},
                {"id":"shaft","ref":"block","mate":{"to":"moving","joint":{"kind":"revolute","position":"-360*travel/lead"}}}
            ]}]
        })).unwrap()
    }

    fn motion(p: &Project) -> Option<Report> {
        let model = Model::build(p).unwrap();
        report(p, &model, "fixture").unwrap()
    }

    #[test]
    fn extracts_bounded_coordinate_and_follower_from_nonzero_home() {
        let r = motion(&fixture()).unwrap();
        assert_eq!(r.controls.len(), 1);
        let c = &r.controls[0];
        assert_eq!((&*c.id, c.min, c.value, c.max), ("travel", 0., 3., 8.));
        assert_eq!(r.joints.len(), 2);
        let parent = &r.joints[0];
        assert_eq!(
            (&*parent.path, parent.leaves.as_slice()),
            (
                "moving",
                ["moving".to_owned(), "shaft".to_owned()].as_slice()
            )
        );
        assert_eq!(r.joints[1].terms[0].scale, -180.);
        assert_eq!(r.rest["moving"][11], 3.);
    }

    #[test]
    fn rejects_geometry_drivers_but_respects_local_shadowing() {
        let mut p = fixture();
        p.parts[0]["features"][0]["size"][0] = json!("travel");
        assert!(motion(&p).is_none());
        p.parts[0]["parameters"] = json!({"travel":7});
        assert_eq!(motion(&p).unwrap().controls[0].id, "travel");
        p.parts[0]["parameters"] = json!({"width":"travel"});
        p.parts[0]["features"][0]["size"][0] = json!("width");
        assert!(motion(&p).is_none());
    }

    #[test]
    fn rejects_nonlinear_and_tightly_limited_followers() {
        let mut p = fixture();
        p.assemblies[0]["instances"][2]["mate"]["joint"]["position"] = json!("travel*travel");
        assert!(motion(&p).is_none());
        p.assemblies[0]["instances"][2]["mate"]["joint"] =
            json!({"kind":"revolute","position":"2*travel","limits":[0,10]});
        assert!(motion(&p).is_none());
    }

    #[test]
    fn exports_sampled_subtrees_and_checks_their_reference_pose() {
        let mut p = fixture();
        p.assemblies.push(json!({"id":"vehicle","instances":[{"id":"axle","ref":"fixture"}],
            "motion_tracks":{"control":"travel","positions":[0,3,8],"tracks":[
                {"path":"axle/fixed","pivot":[120,-50,30],"poses":[[0,1,0,0,0,0,1],[0,0,0,0,0,0,-1],[1,0,0,0,0,1,0]]},
                {"path":"axle","pivot":[0,0,0],"poses":[[-3,0,0,0,0,0,1],[0,0,0,0,0,0,1],[5,0,0,0,0,0,1]]}
            ]}}));
        let model = Model::build(&p).unwrap();
        let table = report(&p, &model, "vehicle")
            .unwrap()
            .unwrap()
            .tracks
            .unwrap();
        assert_eq!(table.tracks[0].path, "axle");
        assert_eq!(table.tracks[1].path, "axle/fixed");
        assert_eq!(table.positions, [0., 3., 8.]);
        for (field, bad) in [
            ("path", json!("ax")),
            ("poses", json!([[0, 0, 0, 0, 0, 0, 1]])),
        ] {
            let mut invalid = p.clone();
            invalid.assemblies[1]["motion_tracks"]["tracks"][0][field] = bad;
            assert!(report(&invalid, &model, "vehicle").is_err());
        }
        p.assemblies[1]["motion_tracks"]["tracks"][0]["poses"][1][0] = json!(0.25);
        assert!(report(&p, &model, "vehicle").is_err());
    }
}
