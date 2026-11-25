use cadex::kernel::Shape;
use cadrum::{DVec3, Solid};

#[test]
fn revolved_silhouettes_visible_and_seam_suppressed() {
    let cylinder = Shape(vec![Solid::cylinder(8., DVec3::Z * 12.)]);
    for view in ["front", "right"] {
        let lines = cylinder.project(view).unwrap();
        for x in [-8., 8.] {
            assert!(
                lines
                    .iter()
                    .filter(|(h, _)| !*h)
                    .flat_map(|(_, p)| p.windows(2))
                    .any(|s| (s[0][0] - x).abs() < 0.03
                        && (s[1][0] - x).abs() < 0.03
                        && (s[0][1] - s[1][1]).abs() > 11.9),
                "{view} missing silhouette {x}"
            );
        }
        assert!(
            !lines
                .iter()
                .flat_map(|(_, p)| p.windows(2))
                .any(|s| s[0][0].abs() < 1.
                    && s[1][0].abs() < 1.
                    && (s[0][1] - s[1][1]).abs() > 11.)
        );
    }
}

#[test]
fn bottom_counterbore_rim_hidden_through_top() {
    let blank = Solid::cube(DVec3::ZERO, DVec3::new(50., 40., 10.));
    let hole = Solid::cylinder(3., DVec3::Z * 10.).translate(DVec3::new(25., 20., 0.));
    let counterbore = Solid::cylinder(6., DVec3::Z * 4.).translate(DVec3::new(25., 20., 0.));
    let part = Shape(vec![(&blank - &hole - &counterbore).build().unwrap()]);
    let lines = part.project("top").unwrap();
    let rim = |p: &[f64; 2], r: f64| ((p[0] - 25.).hypot(p[1] - 20.) - r).abs() < 0.03;
    assert!(
        lines
            .iter()
            .any(|(h, pts)| *h && pts.len() > 20 && pts.iter().all(|p| rim(p, 6.)))
    );
    assert!(
        lines
            .iter()
            .any(|(h, pts)| !*h && pts.len() > 20 && pts.iter().all(|p| rim(p, 3.)))
    );
    assert!(
        !lines
            .iter()
            .any(|(h, pts)| !*h && pts.iter().all(|p| rim(p, 6.)))
    );
}

#[test]
fn fitted_shaft_and_sleeve_keep_only_the_two_hidden_generators() {
    let shaft = Solid::cylinder(9., DVec3::Z * 80.);
    let outer = Solid::cylinder(14., DVec3::Z * 80.);
    let bore = Solid::cylinder(9., DVec3::Z * 80.);
    let sleeve = (&outer - &bore).build().unwrap();
    let fitted = Shape(vec![shaft, sleeve]);
    for view in ["front", "right"] {
        let lines = fitted.project(view).unwrap();
        // A transverse scan through the middle crosses two visible outer
        // silhouettes and the two hidden generators of the fitted diameter.
        let mut crossings = Vec::new();
        for (hidden, line) in &lines {
            for s in line.windows(2) {
                let (a, b) = (s[0], s[1]);
                if (a[1] > 40.) != (b[1] > 40.) {
                    let t = (40. - a[1]) / (b[1] - a[1]);
                    crossings.push((*hidden, a[0] + t * (b[0] - a[0])));
                }
            }
        }
        crossings.sort_by(|a, b| a.1.total_cmp(&b.1));
        assert_eq!(crossings.len(), 4, "{view} crossings: {crossings:?}");
        for ((hidden, x), (wanted_hidden, wanted_x)) in
            crossings
                .into_iter()
                .zip([(false, -14.), (true, -9.), (true, 9.), (false, 14.)])
        {
            assert!(
                hidden == wanted_hidden && (x - wanted_x).abs() < 0.03,
                "{view}: {hidden}, {x}"
            );
        }
    }
    // Both components contribute the same end circle. It remains one visible contact rim.
    let end = fitted.project("top").unwrap();
    let rim: Vec<_> = end
        .iter()
        .filter(|(_, line)| {
            line.len() > 30 && line.iter().all(|p| (p[0].hypot(p[1]) - 9.).abs() < 0.03)
        })
        .collect();
    assert_eq!(rim.len(), 1);
    assert!(!rim[0].0);
}

fn visibility_at(lines: &[cadex::kernel::ProjectedLine], p: [f64; 2]) -> Vec<bool> {
    let mut result = Vec::new();
    for (hidden, path) in lines {
        for segment in path.windows(2) {
            let a = cadrum::DVec2::from_array(segment[0]);
            let b = cadrum::DVec2::from_array(segment[1]);
            let ab = b - a;
            let t = (cadrum::DVec2::from_array(p) - a).dot(ab) / ab.length_squared();
            if (0.0..=1.0).contains(&t)
                && a.lerp(b, t).distance(cadrum::DVec2::from_array(p)) < 1e-6
            {
                result.push(*hidden);
            }
        }
    }
    result
}

#[test]
fn touching_located_blocks_share_one_visible_interface() {
    let block = Solid::cube(DVec3::ZERO, DVec3::splat(10.));
    let next = block.clone().translate(DVec3::X * 10.);
    let lines = Shape(vec![block, next]).project("front").unwrap();
    assert_eq!(visibility_at(&lines, [10., 4.]), [false]);
    assert!(visibility_at(&lines, [5., 5.]).is_empty());
}

#[test]
fn an_independent_foreground_body_hides_only_part_of_the_background_edge() {
    // Tilt the back plate so its near top edge projects at Y=0 while the
    // corresponding bottom edge projects at Y=1. The scan tests one physical edge.
    let back = Solid::cube(DVec3::ZERO, DVec3::new(20., 20., 2.))
        .rotate(DVec3::ZERO, DVec3::X, 30_f64.to_radians())
        .translate(DVec3::Y);
    let cover = Solid::cube(DVec3::new(8., -2., 5.), DVec3::new(12., 4., 6.));
    let lines = Shape(vec![back, cover]).project("top").unwrap();
    assert_eq!(visibility_at(&lines, [4., 0.]), [false]);
    assert_eq!(visibility_at(&lines, [10., 0.]), [true]);
    assert_eq!(visibility_at(&lines, [16., 0.]), [false]);
}
