use cadex::gears::build;
use cadrum::{DVec2, DVec3, Solid, SurfaceKind, Tessellation};
use serde_json::{Value, json};
use std::f64::consts::{PI, TAU};

fn definition(n: u32) -> Value {
    json!({"teeth":n,"module":1.5,"width":6.0,"pressure_angle_deg":20.0,"backlash":0.24,"bore_diameter":6.04})
}

#[test]
fn count_analytic_lands_and_recover_base_circle_from_measured_flank_normal() {
    let gear = build(&definition(18), &json!({})).unwrap();
    let mut tips = 0;
    let mut roots = 0;
    let (pitch, root, tip) = (13.5, 11.625, 15.);
    for f in gear.iter_face() {
        if let Some(s) = f.surface()
            && let SurfaceKind::Cylinder { radius } = s.kind
        {
            if (radius - tip).abs() < 1e-7 {
                tips += 1;
            }
            if (radius - root).abs() < 1e-7 {
                roots += 1;
            }
        }
    }
    assert_eq!((tips, roots), (18, 18));
    // Find the pitch-circle flank at the design tooth thickness. The line of
    // action (flank normal) must be tangent to the analytical base circle.
    let half = (PI * 1.5 / 2. - 0.24 / 2.) / (2. * pitch);
    let target = DVec3::new(pitch * half.cos(), pitch * half.sin(), 3.);
    let (hit, n) = gear
        .iter_face()
        .filter(|f| f.center().x > pitch - 2.)
        .map(|f| f.project(target))
        .min_by(|a, b| a.0.distance(target).total_cmp(&b.0.distance(target)))
        .unwrap();
    assert!(hit.distance(target) < 0.002);
    assert!((2. * hit.truncate().length() - 27.).abs() < 0.003);
    let measured_base = 2. * hit.truncate().perp_dot(n.truncate().normalize()).abs();
    assert!(
        (measured_base - 27. * 20f64.to_radians().cos()).abs() < 0.003,
        "base diameter {measured_base}"
    );
}

fn outline(gear: &Solid) -> Vec<[DVec2; 2]> {
    let tol = Tessellation {
        deflection_linear: 0.0003,
        deflection_angular: 0.03,
        relative_linear: false,
    };
    gear.iter_edge()
        .filter(|e| (e.start_point().z - 6.).abs() < 1e-7 && (e.end_point().z - 6.).abs() < 1e-7)
        .flat_map(|edge| {
            edge.approximation_segments(tol)
                .windows(2)
                .map(|pair| [pair[0].truncate(), pair[1].truncate()])
                .collect::<Vec<_>>()
        })
        .collect()
}

fn moved(segs: &[[DVec2; 2]], angle: f64, x: f64) -> Vec<[DVec2; 2]> {
    let unit = DVec2::from_angle(angle);
    segs.iter()
        .map(|s| s.map(|p| unit.rotate(p) + DVec2::X * x))
        .collect()
}

fn segment_distance(a: DVec2, e: [DVec2; 2]) -> f64 {
    let d = e[1] - e[0];
    let t = ((a - e[0]).dot(d) / d.length_squared()).clamp(0., 1.);
    (a - (e[0] + t * d)).length()
}

fn separation(left: &[[DVec2; 2]], right: &[[DVec2; 2]]) -> f64 {
    let mut gap: f64 = 1.;
    for a in left {
        if a[0].x.max(a[1].x) < 10.5 {
            continue;
        }
        for b in right {
            let lo = a[0].min(a[1]) - DVec2::splat(gap);
            let hi = a[0].max(a[1]) + DVec2::splat(gap);
            if b[0].max(b[1]).cmplt(lo).any() || b[0].min(b[1]).cmpgt(hi).any() {
                continue;
            }
            let ad = a[1] - a[0];
            let bd = b[1] - b[0];
            if ad.perp_dot(b[0] - a[0]) * ad.perp_dot(b[1] - a[0]) < 0.
                && bd.perp_dot(a[0] - b[0]) * bd.perp_dot(a[1] - b[0]) < 0.
            {
                return 0.;
            }
            gap = gap
                .min(segment_distance(a[0], *b))
                .min(segment_distance(a[1], *b))
                .min(segment_distance(b[0], *a))
                .min(segment_distance(b[1], *a));
        }
    }
    gap
}

#[test]
fn meshing_teeth_clear_for_one_tooth_period_and_intersect_when_misindexed() {
    let pinion = build(&definition(18), &json!({})).unwrap();
    let wheel = build(&definition(36), &json!({})).unwrap();
    let p = outline(&pinion);
    let w = outline(&wheel);
    let nominal = 0.24 * 20f64.to_radians().cos() / 2.;
    for step in 0..=12 {
        let angle = (TAU / 18.) * f64::from(step) / 12.;
        let phased = PI / 36. - angle / 2.;
        let distance = separation(&moved(&p, angle, 0.), &moved(&w, phased, 40.5));
        assert!(
            (distance - nominal).abs() < 0.004,
            "sample {step}: gap {distance}, expected {nominal}"
        );
    }
    let correct = wheel.clone().rotate_z(PI / 36.).translate(DVec3::X * 40.5);
    let overlap: f64 = (&pinion * &correct)
        .build_vec()
        .unwrap()
        .iter()
        .map(Solid::volume)
        .sum();
    assert!(overlap < 1e-6);
    let wrong = wheel.translate(DVec3::X * 40.5);
    let interference: f64 = (&pinion * &wrong)
        .build_vec()
        .unwrap()
        .iter()
        .map(Solid::volume)
        .sum();
    assert!(interference > 1.);
}

#[test]
fn unsupported_gears_have_actionable_errors() {
    for (field, val) in [
        ("teeth", json!(12)),
        ("teeth", json!(24.5)),
        ("module", json!(0)),
        ("origin", json!([1e100, 0, 0])),
        ("module", json!(1e100)),
        ("pressure_angle_deg", json!(45)),
        ("backlash", json!(-0.1)),
        ("backlash", json!(4.5)),
        ("bore_diameter", json!(25)),
        ("width", json!(0)),
    ] {
        let mut spec = definition(18);
        spec[field] = val;
        assert!(build(&spec, &json!({})).is_err(), "{field}");
    }
}
