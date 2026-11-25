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
    fn agrees(&self, other: &Self, length: f64, absolute: f64, relative: f64) -> bool {
        self.center.distance(other.center) < length
            && self.low.distance(other.low) < length
            && self.high.distance(other.high) < length
            && (self.volume - other.volume).abs() < absolute + self.volume.abs() * relative
            && (self.area - other.area).abs() < absolute + self.area.abs() * relative
    }

    // Import compares two translations of the same STEP master. Keep its existing tolerances.
    pub(crate) fn matches(&self, other: &Self) -> bool {
        self.agrees(
            other,
            2e-5 + (self.high - self.low).length() * 1e-8,
            1e-6,
            1e-8,
        )
    }

    fn matches_export(&self, other: &Self) -> bool {
        self.agrees(other, EXCHANGE_LENGTH, 1e-5, 1e-7)
    }
}

// A STEP reader may reorder solids, and multiple coincident components can lie within
// tolerance of the same solid. Consume each expected occurrence exactly once.
fn match_occurrences(expected: &[Signature], actual: &[Signature]) -> Result<(), usize> {
    if expected
        .iter()
        .zip(actual)
        .all(|(a, b)| a.matches_export(b))
    {
        return Ok(());
    }
    let mut by_x: Vec<usize> = (0..actual.len()).collect();
    by_x.sort_unstable_by(|&a, &b| actual[a].low.x.total_cmp(&actual[b].low.x));
    let mut candidates = Vec::with_capacity(expected.len());
    for (i, e) in expected.iter().enumerate() {
        let start = by_x.partition_point(|&k| actual[k].low.x < e.low.x - EXCHANGE_LENGTH);
        let end = by_x.partition_point(|&k| actual[k].low.x <= e.low.x + EXCHANGE_LENGTH);
        let matches: Vec<_> = by_x[start..end]
            .iter()
            .copied()
            .filter(|&k| e.matches_export(&actual[k]))
            .collect();
        if matches.is_empty() {
            return Err(i);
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
                return Err(start);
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
    Ok(())
}

/// Compare the STEP reader's placed solids to every installed definition in the source model.
pub fn verify_roundtrip(model: &Model, id: &str, reread: &Shape) -> Result<()> {
    let source = model.shape(id)?;
    ensure!(
        source.0.len() == reread.0.len(),
        "STEP round-trip for {id}: expected {} installed solids, reopened {}",
        source.0.len(),
        reread.0.len()
    );
    let expected: Vec<_> = source.0.iter().map(Signature::from).collect();
    let leaves = model.leaves(id).ok();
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
            let detail = if candidates.is_empty() {
                format!("bounds {:?} to {:?} mm", low.to_array(), high.to_array())
            } else {
                format!(
                    "source occurrences with matching bounds: {}",
                    candidates.join(", ")
                )
            };
            format!(
                "Invalid solid in reopened STEP {id}, solid {} of {} ({detail})",
                i + 1,
                expected.len()
            )
        })?;
    }
    let actual: Vec<_> = reread.0.iter().map(Signature::from).collect();
    if let Err(i) = match_occurrences(&expected, &actual) {
        let s = &expected[i];
        bail!(
            "STEP round-trip for {id}: no one-to-one geometry match for {} at centre {:?} mm, volume {:.6} mm³ and area {:.6} mm²",
            name(i),
            s.center.to_array(),
            s.volume,
            s.area
        );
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
        assert!(match_occurrences(&expected, &actual).is_ok());
        let missing = [make(-0.00004), make(10.), make(0.00008), make(12.)];
        assert_eq!(match_occurrences(&expected, &missing), Err(3));
    }
}
