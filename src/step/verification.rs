use crate::{integrity, kernel::Shape, project::Model};
use anyhow::{Context, Result, bail, ensure};
use cadrum::{DVec3, Solid};
use std::collections::VecDeque;

pub(crate) struct Signature {
    center: DVec3,
    volume: f64,
    area: f64,
    low: DVec3,
    high: DVec3,
}

impl From<&Solid> for Signature {
    fn from(solid: &Solid) -> Self {
        let [low, high] = solid.bounding_box();
        Self {
            center: solid.center(),
            volume: solid.volume(),
            area: solid.area(),
            low,
            high,
        }
    }
}

const EXCHANGE_LENGTH: f64 = 1e-4;

impl Signature {
    fn mass_properties_agree(
        &self,
        other: &Self,
        length: f64,
        absolute: f64,
        relative: f64,
    ) -> bool {
        self.center.distance(other.center) < length
            && (self.volume - other.volume).abs() < absolute + self.volume.abs() * relative
            && (self.area - other.area).abs() < absolute + self.area.abs() * relative
    }

    fn bounds_agree(&self, other: &Self, length: f64) -> bool {
        self.low.distance(other.low) < length && self.high.distance(other.high) < length
    }

    // Import compares two translations of the same STEP master. Keep its existing tolerances.
    pub(crate) fn matches(&self, other: &Self) -> bool {
        let length = 2e-5 + (self.high - self.low).length() * 1e-8;
        self.mass_properties_agree(other, length, 1e-6, 1e-8) && self.bounds_agree(other, length)
    }
}

// A STEP reader may reorder solids, and multiple coincident components can lie within
// tolerance of the same solid. Consume each expected occurrence exactly once.
fn unmatched_occurrence(
    expected: &[Signature],
    actual: &[Signature],
    mut precise_box_match: impl FnMut(usize, usize) -> Result<bool>,
) -> Result<Option<usize>> {
    let mut agrees = |i: usize, j: usize| -> Result<bool> {
        let (e, a) = (&expected[i], &actual[j]);
        if !e.mass_properties_agree(a, EXCHANGE_LENGTH, 1e-5, 1e-7) {
            return Ok(false);
        }
        if e.bounds_agree(a, EXCHANGE_LENGTH) {
            return Ok(true);
        }
        precise_box_match(i, j)
    };
    let mut ordered = true;
    for i in 0..expected.len() {
        if !agrees(i, i)? {
            ordered = false;
            break;
        }
    }
    if ordered {
        return Ok(None);
    }
    let mut by_x: Vec<usize> = (0..actual.len()).collect();
    by_x.sort_unstable_by(|&a, &b| actual[a].center.x.total_cmp(&actual[b].center.x));
    let mut candidates = Vec::with_capacity(expected.len());
    for (i, e) in expected.iter().enumerate() {
        let start = by_x.partition_point(|&k| actual[k].center.x < e.center.x - EXCHANGE_LENGTH);
        let end = by_x.partition_point(|&k| actual[k].center.x <= e.center.x + EXCHANGE_LENGTH);
        let mut matches = Vec::new();
        for &j in &by_x[start..end] {
            if agrees(i, j)? {
                matches.push(j);
            }
        }
        if matches.is_empty() {
            return Ok(Some(i));
        }
        candidates.push(matches);
    }

    let mut owner: Vec<Option<usize>> = vec![None; actual.len()];
    let mut assigned = vec![None; expected.len()];
    let mut seen = vec![usize::MAX; actual.len()];
    let mut via = vec![0; actual.len()];
    for start in 0..expected.len() {
        let mut queue = VecDeque::from([start]);
        let free = 'search: loop {
            let Some(e) = queue.pop_front() else {
                return Ok(Some(start));
            };
            for &a in &candidates[e] {
                if seen[a] == start {
                    continue;
                }
                seen[a] = start;
                via[a] = e;
                match owner[a] {
                    None => break 'search a,
                    Some(other) => queue.push_back(other),
                }
            }
        };
        let mut a = free;
        loop {
            let e = via[a];
            owner[a] = Some(e);
            match assigned[e].replace(a) {
                None => break,
                Some(previous) => a = previous,
            }
        }
    }
    Ok(None)
}

fn precise_bounds(solid: &Solid, cached: &mut Option<[DVec3; 2]>) -> Result<[DVec3; 2]> {
    if let Some(b) = *cached {
        return Ok(b);
    }
    let b = integrity::optimal_bounds(solid)?;
    *cached = Some(b);
    Ok(b)
}

/// Compare the STEP reader's placed solids to every installed definition in the source model.
pub fn verify_roundtrip(model: &Model, id: &str, reread: &Shape) -> Result<()> {
    verify_shapes(id, model.shape(id)?, reread, model.leaves(id).ok())
}

pub(crate) fn verify_shapes(
    id: &str,
    source: &Shape,
    reread: &Shape,
    leaves: Option<&[crate::assemblies::Occurrence]>,
) -> Result<()> {
    ensure!(
        source.0.len() == reread.0.len(),
        "STEP round-trip for {id}: expected {} installed solids, reopened {}",
        source.0.len(),
        reread.0.len()
    );
    let mut expected: Vec<_> = source.0.iter().map(Signature::from).collect();
    let name = |i: usize| match leaves.and_then(|items| items.get(i)) {
        Some(leaf) => format!("{} ({})", leaf.path, leaf.reference),
        None => id.to_owned(),
    };
    for (i, solid) in reread.0.iter().enumerate() {
        integrity::validate(solid).with_context(|| {
            let [low, high] = solid.bounding_box();
            let candidates: Vec<_> = expected
                .iter()
                .enumerate()
                .filter(|(_, s)| {
                    s.low.distance(low) < EXCHANGE_LENGTH && s.high.distance(high) < EXCHANGE_LENGTH
                })
                .map(|(j, _)| name(j))
                .take(5)
                .collect();
            let mut detail = format!("bounds {:?} to {:?} mm", low.to_array(), high.to_array());
            if !candidates.is_empty() {
                detail.push_str(", source occurrences with matching bounds: ");
                detail.push_str(&candidates.join(", "));
            }
            format!(
                "Invalid solid in reopened STEP {id}, solid {} of {} ({detail})",
                i + 1,
                expected.len()
            )
        })?;
    }
    let mut actual: Vec<_> = reread.0.iter().map(Signature::from).collect();
    // OCCT's fast enclosing box can be inflated by the knot spacing of a
    // surface trim. Resolve only cases whose centroid, volume and area agree
    // but whose conservative boxes differ. Every solid is measured at most once.
    let mut source_bounds = vec![None; expected.len()];
    let mut read_bounds = vec![None; actual.len()];
    let mut tight = |i: usize, j: usize| -> Result<bool> {
        let a = precise_bounds(&source.0[i], &mut source_bounds[i])?;
        let b = precise_bounds(&reread.0[j], &mut read_bounds[j])?;
        Ok(a[0].distance(b[0]) < EXCHANGE_LENGTH && a[1].distance(b[1]) < EXCHANGE_LENGTH)
    };
    if unmatched_occurrence(&expected, &actual, &mut tight)?.is_some() {
        // A STEP reader can reparameterise an unchanged trimmed face. Retry
        // with adaptive integration under the same geometry tolerances.
        for (signatures, solids) in [(&mut expected, &source.0), (&mut actual, &reread.0)] {
            for (signature, solid) in signatures.iter_mut().zip(solids) {
                (signature.volume, signature.area, signature.center) =
                    integrity::exchange_properties(solid)?;
            }
        }
        if let Some(i) = unmatched_occurrence(&expected, &actual, tight)? {
            let s = &expected[i];
            bail!(
                "STEP round-trip for {id}: no one-to-one geometry match for {} at centre {:?} mm, volume {:.6} mm³ and area {:.6} mm²",
                name(i),
                s.center.to_array(),
                s.volume,
                s.area
            );
        }
    }
    let source_volume: f64 = expected.iter().map(|s| s.volume).sum();
    let read_volume: f64 = actual.iter().map(|s| s.volume).sum();
    ensure!(
        (read_volume - source_volume).abs() <= 1e-5 + source_volume.abs() * 1e-7,
        "STEP round-trip for {id}: total volume changed from {source_volume} to {read_volume} mm³"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Project;
    use serde_json::json;

    #[test]
    fn checks_every_internal_occurrence_even_if_total_volume_and_envelope_match() {
        let p: Project = serde_json::from_value(json!({
            "format":"cadex/1","units":"mm","parts":[{"id":"cube","features":[
                {"id":"stock","op":"box","size":[10,10,10]}]}],
            "assemblies":[{"id":"row","instances":[
                {"id":"west","ref":"cube"}, {"id":"centre","ref":"cube","translation":[20,0,0]},
                {"id":"east","ref":"cube","translation":[40,0,0]}]}]
        }))
        .unwrap();
        let m = Model::build(&p).unwrap();
        let original = m.shape("row").unwrap();
        let mut reread = original.clone();
        reread.0.reverse();
        verify_roundtrip(&m, "row", &reread).unwrap();
        reread.0[1] = reread.0[1].clone().translate(DVec3::new(3., 0., 0.));
        assert_eq!(original.bounds(), reread.bounds());
        assert!((original.volume() - reread.volume()).abs() < 1e-8);
        let error = verify_roundtrip(&m, "row", &reread)
            .unwrap_err()
            .to_string();
        assert!(error.contains("centre (cube)"), "{error}");
    }

    #[test]
    fn tight_extents_still_reject_a_rotated_oblong_with_the_same_mass_properties() {
        let p: Project = serde_json::from_value(json!({
            "format":"cadex/1","units":"mm","parts":[{"id":"block","features":[
                {"id":"stock","op":"box","origin":[-5,-10,-1.5],"size":[10,20,3]}
            ]}]
        }))
        .unwrap();
        let model = Model::build(&p).unwrap();
        let mut reread = model.shape("block").unwrap().clone();
        reread.0[0] =
            reread.0[0]
                .clone()
                .rotate(DVec3::ZERO, DVec3::Z, std::f64::consts::FRAC_PI_2);
        assert!(verify_roundtrip(&model, "block", &reread).is_err());
    }

    #[test]
    fn matching_reassigns_close_placements_and_counts_coincident_instances() {
        let make = |x| {
            let p = DVec3::new(x, 0., 0.);
            Signature {
                center: p,
                low: p,
                high: p + DVec3::ONE,
                area: 6.,
                volume: 1.,
            }
        };
        // The first expected solid can match either read solid. Only the
        // nearer-left candidate is admissible for the second expected solid.
        let expected = [make(0.), make(-0.00009), make(10.), make(10.)];
        let actual = [make(-0.00004), make(10.), make(0.00008), make(10.)];
        assert_eq!(
            unmatched_occurrence(&expected, &actual, |_, _| Ok(false)).unwrap(),
            None
        );
        let missing = [make(-0.00004), make(10.), make(0.00008), make(12.)];
        assert_eq!(
            unmatched_occurrence(&expected, &missing, |_, _| Ok(false)).unwrap(),
            Some(3)
        );
    }
}
