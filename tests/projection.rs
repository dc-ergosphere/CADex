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
