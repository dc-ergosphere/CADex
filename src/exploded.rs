//! Drawing-authored presentation placements in the requested assembly's installed axes.
use crate::{
    assembly_sheet,
    project::{self, Model, Project},
};
use anyhow::{Context, Result, bail, ensure};
use glam::{DMat4, DVec3};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, hash_map::Entry};

#[derive(Clone, Serialize)]
pub struct Balloon {
    pub item: usize,
    pub path: String,
    pub part: String,
    pub reference: String,
    pub face_index: usize,
    pub installed_mm: [f64; 3],
    pub offset_mm: [f64; 2],
}

#[derive(Clone, Default, Serialize)]
pub struct Layout {
    pub offsets: BTreeMap<String, [f64; 3]>,
    pub balloons: Vec<Balloon>,
}

#[derive(Serialize)]
pub struct Preset {
    pub drawing: String,
    pub number: String,
    pub title: String,
    pub notes: Vec<String>,
    pub scope: String,
    #[serde(flatten)]
    pub layout: Layout,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub exploded_views: Vec<Preset>,
    pub exploded_warnings: Vec<String>,
}

fn join(parent: &str, path: &str) -> String {
    if parent.is_empty() {
        path.to_owned()
    } else {
        format!("{parent}/{path}")
    }
}
impl Layout {
    fn placed(&self, scope: &str, pose: DMat4) -> Self {
        let offsets = self
            .offsets
            .iter()
            .map(|(key, p)| {
                (
                    join(scope, key),
                    pose.transform_vector3(DVec3::from(*p)).to_array(),
                )
            })
            .collect();
        let balloons = self
            .balloons
            .iter()
            .map(|b| Balloon {
                path: join(scope, &b.path),
                installed_mm: pose
                    .transform_point3(DVec3::from(b.installed_mm))
                    .to_array(),
                ..b.clone()
            })
            .collect();
        Self { offsets, balloons }
    }
}

pub fn report(project: &Project, model: &Model, object: &str) -> Result<Report> {
    let mut result = Report::default();
    let mut sheets: HashMap<&str, Vec<&Value>> = HashMap::new();
    for sheet in &project.drawings {
        if sheet.get("exploded").is_some() || sheet.get("balloons").is_some() {
            sheets
                .entry(sheet["ref"].as_str().unwrap_or(""))
                .or_default()
                .push(sheet);
        }
    }
    if sheets.is_empty() {
        return Ok(result);
    }
    let mut cached = HashMap::new();
    let mut pending = vec![(object, String::new(), DMat4::IDENTITY)];
    while let Some((subject, scope, pose)) = pending.pop() {
        for sheet in sheets.get(subject).into_iter().flatten() {
            let id = sheet["id"].as_str().unwrap_or("(unnamed)");
            let data = match cached.entry(id) {
                Entry::Occupied(e) => e.into_mut(),
                Entry::Vacant(e) => {
                    let local = (|| -> Result<_> {
                        let spec = project::resolve_drawing(project, sheet)?;
                        ensure!(
                            spec["balloons"].is_null()
                                || spec["balloons"].as_array().is_some_and(Vec::is_empty)
                                || spec["parts_list"] == true,
                            "balloons require a parts list"
                        );
                        let (_, _, layout) = assembly_sheet::presentation(project, model, &spec)?;
                        let number = project::drawing_number(
                            spec.get("number"),
                            model.parameters(subject)?,
                            subject,
                        )?;
                        Ok((
                            number,
                            spec["title"].as_str().unwrap_or(id).to_owned(),
                            spec.get("notes")
                                .cloned()
                                .map(serde_json::from_value::<Vec<String>>)
                                .transpose()?
                                .unwrap_or_default(),
                            layout,
                        ))
                    })();
                    e.insert(match local {
                        Ok(data) => Some(data),
                        Err(error) => {
                            result.exploded_warnings.push(format!("{id}: {error:#}"));
                            None
                        }
                    })
                }
            };
            if let Some((number, title, notes, layout)) = data
                && (!layout.offsets.is_empty() || !layout.balloons.is_empty())
            {
                result.exploded_views.push(Preset {
                    drawing: id.into(),
                    number: number.clone(),
                    title: title.clone(),
                    notes: notes.clone(),
                    scope: scope.clone(),
                    layout: layout.placed(&scope, pose),
                });
            }
        }
        for child in model.children(subject)?.iter().rev() {
            pending.push((
                &child.reference,
                join(&scope, &child.path),
                pose * DMat4::from_cols_array(&child.transform).transpose(),
            ));
        }
    }
    Ok(result)
}

pub fn select<'a>(report: &'a Report, drawing: &str, scope: Option<&str>) -> Result<&'a Preset> {
    let mut choices = report
        .exploded_views
        .iter()
        .filter(|p| p.drawing == drawing && scope.is_none_or(|s| s == p.scope));
    let first = choices.next().with_context(|| {
        format!(
            "No exploded drawing {drawing:?} at the requested occurrence{}",
            report
                .exploded_warnings
                .first()
                .map_or(String::new(), |w| format!(" ({w})"))
        )
    })?;
    if choices.next().is_some() {
        bail!("Drawing {drawing:?} applies at multiple occurrences; specify --scope")
    }
    Ok(first)
}
