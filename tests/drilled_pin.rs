use cadex::{
    integrity,
    project::{self, Model},
    step,
};
use cadrum::{DVec3, SurfaceKind};
use serde_json::json;

#[test]
fn depth_to_far_tangent_exchanges_and_a_shallower_drill_keeps_its_bottom() {
    let mut project = project::empty();
    project.parts.push(json!({"id":"rod","features":[
        {"id":"blank","op":"cylinder","axis":[1,0,0],"diameter":6,"length":91},
        {"id":"pin","op":"holes","axis":[0,0,-1],"diameter":2,
         "depth":6,"centers":[[85,0,3]]}]}));
    for (depth, floor) in [(6., None), (5.95, Some(-2.95)), (4., Some(-1.))] {
        project.parts[0]["features"][1]["depth"] = json!(depth);
        let model = Model::build(&project).unwrap();
        let mut exchange = Vec::new();
        step::write(&model, "rod", &mut exchange).unwrap();
        let solids = step::read_solids(&exchange).unwrap();
        assert_eq!(solids.len(), 1);
        integrity::validate(&solids[0]).unwrap();
        let mut floor_heights: Vec<f64> = Vec::new();
        let mut diameters: Vec<f64> = Vec::new();
        for face in solids[0].iter_face() {
            let surface = face.surface().unwrap();
            match surface.kind {
                SurfaceKind::Plane if surface.axis_z.dot(DVec3::Z).abs() > 1. - 1e-10 => {
                    floor_heights.push(surface.origin.z);
                }
                SurfaceKind::Cylinder { radius } => diameters.push(2. * radius),
                _ => (),
            }
        }
        diameters.sort_by(f64::total_cmp);
        assert_eq!(diameters, [2., 6.]);
        if let Some(z) = floor {
            assert_eq!(floor_heights.len(), 1);
            assert!((floor_heights[0] - z).abs() < 1e-8);
        } else {
            assert!(floor_heights.is_empty());
        }
    }
}
