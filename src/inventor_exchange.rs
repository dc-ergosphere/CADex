//! Write an external Inventor iLogic rule for the exact accompanying STEP.
//! Every native rigid-link assembly uses the issued assembly's world frame at
//! rest. This keeps imported part definition frames independent of joint datums.
use crate::{
    motion_exchange::{Kind, Mechanism, Transform},
    project::Model,
};
use anyhow::{Result, ensure};
use glam::{DMat4, DVec3};
use sha2::{Digest, Sha256};
use std::{fmt::Write as _, io::Write};

fn matrix(rows: &Transform) -> DMat4 {
    DMat4::from_cols_array(rows).transpose()
}

fn numeric(value: f64) -> String {
    format!("{value:.16E}R")
}

fn array(values: &[f64]) -> String {
    format!(
        "New Double() {{{}}}",
        values
            .iter()
            .copied()
            .map(numeric)
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn frame(m: DMat4) -> String {
    array(&m.transpose().to_cols_array()[..12])
}

// Labels are user data. Keep control characters and quotes out of VB source.
fn label(text: &str) -> String {
    use base64::{Engine, engine::general_purpose::STANDARD};
    format!("DecodeLabel(\"{}\")", STANDARD.encode(text))
}

/// Write a self-contained external rule. Part volumes and installed centres
/// identify geometry even when the importer's occurrence labels change.
pub fn write_rule(
    model: &Model,
    root: &str,
    mech: &Mechanism,
    step_bytes: &[u8],
    mut out: impl Write,
) -> Result<()> {
    ensure!(root == mech.root, "Mismatched Inventor mechanism root");
    let mut plan = String::new();
    writeln!(
        plan,
        "        stepHash = \"{:X}\"",
        Sha256::digest(step_bytes)
    )?;
    for (idx, link) in mech.links.iter().enumerate() {
        writeln!(plan, "        AddLink({})", label(&link.id))?;
        for leaf in &link.leaves {
            let part = model.shape(&leaf.reference)?;
            let volume = part.volume();
            let centroid = part
                .0
                .iter()
                .map(|s| DVec3::from_array(s.center().to_array()) * (s.volume() / volume))
                .sum::<DVec3>();
            let world = matrix(&leaf.world).transform_point3(centroid);
            writeln!(
                plan,
                "        AddLeaf({idx}, {}, {}, {}, {})",
                label(&leaf.path),
                label(model.product_name(&leaf.reference)?),
                numeric(volume),
                array(&world.to_array())
            )?;
        }
    }
    for j in &mech.joints {
        let pf = matrix(&mech.links[j.parent].world) * matrix(&j.parent_frame);
        let cf = matrix(&mech.links[j.child].world) * matrix(&j.child_frame);
        let slider = j.kind == Kind::Slider;
        ensure!(
            slider || j.limits.is_none(),
            "Inventor adapter does not support authored angular stop limits at {}",
            j.path
        );
        ensure!(
            slider
                || mech
                    .drives
                    .iter()
                    .any(|d| mech.joints[d.revolute].path == j.path),
            "Inventor adapter requires a coupled slider to bound rotary travel at {}",
            j.path
        );
        writeln!(
            plan,
            "        AddJoint({}, {}, {}, {}, {}, {}, {}, {}, {})",
            label(&j.path),
            if slider { "True" } else { "False" },
            j.parent,
            j.child,
            frame(pf),
            frame(cf),
            numeric(j.home),
            numeric(j.range[0]),
            numeric(j.range[1])
        )?;
    }
    for d in &mech.drives {
        let j = &mech.joints[d.slider];
        let forward = j.range[1] - j.home;
        let backward = j.home - j.range[0];
        let room = if forward >= backward {
            forward
        } else {
            -backward
        };
        let full_travel = room.signum() * d.mm_per_revolution.abs().min(room.abs());
        let probe = room.signum() * (0.25 * d.mm_per_revolution.abs()).min(room.abs());
        ensure!(
            probe.abs() > 1e-7,
            "No usable Inventor motion test travel at {}",
            j.path
        );
        writeln!(
            plan,
            "        AddDrive({}, {}, {}, {}, {})",
            d.slider,
            d.revolute,
            numeric(d.mm_per_revolution),
            numeric(probe),
            numeric(full_travel)
        )?;
        let mut deltas = vec![DMat4::IDENTITY; mech.links.len()];
        for joint in &mech.joints {
            let q = if joint.control == j.control {
                probe / j.scale * joint.scale
            } else {
                0.0
            };
            let base = matrix(&mech.links[joint.parent].world) * matrix(&joint.parent_frame);
            let movement = match joint.kind {
                Kind::Slider => DMat4::from_translation(DVec3::Z * q),
                Kind::Revolute => DMat4::from_rotation_z(q.to_radians()),
            };
            deltas[joint.child] = deltas[joint.parent] * base * movement * base.inverse();
        }
        for delta in deltas {
            writeln!(plan, "        LastDrive.Expected.Add({})", frame(delta))?;
        }
    }
    let template = include_str!("inventor_exchange/Build mechanism.iLogicVb");
    ensure!(
        template.matches("' GENERATED_PLAN").count() == 1,
        "Missing Inventor plan insertion point"
    );
    out.write_all(
        template
            .replace("' GENERATED_PLAN", plan.trim_end())
            .as_bytes(),
    )?;
    Ok(())
}
