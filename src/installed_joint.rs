//! Resolve one physical joint by its installed path through the assembly tree.
use crate::{
    assemblies,
    project::{Model, Project, evaluated_spec},
};
use anyhow::{Context, Result};
use glam::DMat4;
use serde_json::Value;

fn assembly_spec(project: &Project, id: &str) -> Result<Value> {
    let spec = project
        .assemblies
        .iter()
        .find(|a| a["id"] == id)
        .with_context(|| format!("Expected an assembly for continuous clearance, got {id}"))?;
    evaluated_spec(project, spec)
}

/// Follow the occurrence tree down to the one physical joint. Other uses of
/// the same assembly definition keep their own placement and joint coordinates.
pub(crate) fn resolve(
    project: &Project,
    model: &Model,
    root: &str,
    path: &str,
    range: [f64; 2],
    kind: assemblies::JointKind,
) -> Result<(assemblies::PhysicalJoint, String)> {
    let mut owner = root;
    let mut world = DMat4::IDENTITY;

    let mut components = path.split('/').peekable();
    while let Some(id) = components.next() {
        let child = model
            .children(owner)?
            .iter()
            .find(|c| c.path == id)
            .with_context(|| format!("Unknown joint occurrence {path} in {root}"))?;
        world *= DMat4::from_cols_array(&child.transform).transpose();
        if components.peek().is_none() {
            let joint = assemblies::physical_joint(
                &assembly_spec(project, owner)?,
                id,
                world,
                model.datums(&child.reference)?,
                range,
                kind,
            )
            .map_err(anyhow::Error::msg)?;
            let prefix = path.strip_suffix(id).unwrap();
            return Ok((joint, prefix.to_string()));
        }
        owner = &child.reference;
    }
    anyhow::bail!("Missing joint occurrence")
}

pub(crate) fn moves(joint: &assemblies::PhysicalJoint, prefix: &str, path: &str) -> bool {
    path.strip_prefix(prefix)
        .and_then(|tail| tail.split('/').next())
        .is_some_and(|id| joint.moving.contains(id))
}
