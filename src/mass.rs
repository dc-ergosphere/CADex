use crate::{
    kernel::Shape,
    project::{Model, Project},
};
use anyhow::{Context, Result, ensure};
use cadrum::{DMat3, DVec3};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Material {
    pub name: String,
    pub density_kg_m3: f64,
}

pub fn validate(p: &Project) -> Result<()> {
    for (id, m) in &p.materials {
        ensure!(
            !m.name.trim().is_empty() && m.density_kg_m3.is_finite() && m.density_kg_m3 > 0.,
            "Invalid material {id}"
        );
    }
    for part in &p.parts {
        if let Some(id) = part.get("material_id") {
            ensure!(
                p.materials
                    .contains_key(id.as_str().context("Expected material_id string")?),
                "Unknown material {id} on {}",
                part["id"]
            );
        }
    }
    Ok(())
}

pub fn properties(p: &Project, m: &Model, id: &str) -> Result<Value> {
    let mut bodies = Vec::new();
    let mut add = |path: &str, part_id: &str, shape: Shape| -> Result<()> {
        let part = p
            .parts
            .iter()
            .find(|s| s["id"] == part_id)
            .context("Missing part")?;
        let key = part["material_id"]
            .as_str()
            .with_context(|| format!("Assign material_id to {part_id} for mass properties"))?;
        let density = p
            .materials
            .get(key)
            .context("Undefined material")?
            .density_kg_m3
            / 1e9;
        for solid in shape.0 {
            bodies.push((path.to_owned(), part_id.to_owned(), density, solid));
        }
        Ok(())
    };
    if p.parts.iter().any(|s| s["id"] == id) {
        add(id, id, m.shape(id)?.clone())?
    } else {
        for occ in m.leaves(id)? {
            add(
                &occ.path,
                &occ.reference,
                m.shape(&occ.reference)?
                    .transformed(occ.transform)
                    .map_err(anyhow::Error::msg)?,
            )?;
        }
    }
    let mass = bodies
        .iter()
        .map(|(_, _, d, s)| d * s.volume())
        .sum::<f64>();
    ensure!(mass > 0. && mass.is_finite(), "Invalid total mass");
    let center = bodies
        .iter()
        .map(|(_, _, d, s)| s.center() * (d * s.volume() / mass))
        .sum::<DVec3>();
    let mut inertia = DMat3::ZERO;
    let mut items = Vec::new();
    for (path, part, density, solid) in bodies {
        let kg = density * solid.volume();
        items.push(json!({"occurrence":path,"part":part,"mass_kg":kg,"center_mm":solid.center().to_array()}));
        // The kernel tensor is about the current coordinate origin. Translate to
        // the combined centre first, then convert mm² to m².
        inertia += solid.translate(-center).inertia() * (density / 1e6);
    }
    Ok(
        json!({"object":id,"mass_kg":mass,"center_mm":center.to_array(),"inertia_at_center_kg_m2":inertia.transpose().to_cols_array_2d(),"items":items}),
    )
}
