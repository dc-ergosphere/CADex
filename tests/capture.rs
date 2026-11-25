use serde_json::Value;
use std::{fs, io::Cursor, path::Path, process::Command};

fn run(dir: &Path, args: &[&str], success: bool) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_cadex"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    let response: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output.status.success(), success, "{response}");
    response
}
fn pixels(bytes: &[u8]) -> (usize, Vec<u8>) {
    let mut decoder = png::Decoder::new(Cursor::new(bytes)).read_info().unwrap();
    let mut rgb = vec![0; decoder.output_buffer_size()];
    let info = decoder.next_frame(&mut rgb).unwrap();
    assert_eq!(
        (info.width, info.height, info.color_type),
        (320, 240, png::ColorType::Rgb)
    );
    (info.width as usize, rgb)
}
#[test]
fn captured_pixels_show_real_through_holes_and_change_with_the_camera_and_mode() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    fs::write(
        dir.join("plate.json"),
        include_bytes!("../examples/plate.json"),
    )
    .unwrap();
    let capture = |view, mode| {
        run(
            dir,
            &[
                "capture",
                "plate.json",
                "plate",
                "plate.png",
                "--width",
                "320",
                "--height",
                "240",
                "--view",
                view,
                "--mode",
                mode,
            ],
            true,
        );
        fs::read(dir.join("plate.png")).unwrap()
    };
    let top = capture("top", "shaded");
    let (w, rgb) = pixels(&top);
    let pixel = |x, y| &rgb[(y * w + x) * 3..(y * w + x) * 3 + 3];
    let bg = pixel(0, 0);
    assert_ne!(pixel(160, 120), bg);
    // Projected XY centres of the four 6.6 mm holes in a 100 x 60 plate.
    for x in [51, 269] {
        for y in [66, 174] {
            assert_eq!(pixel(x, y), bg);
        }
    }
    let side = capture("front", "shaded");
    assert_ne!(side, top);
    let wire = capture("top", "wireframe");
    assert_ne!(wire, top);
    let (_, lines) = pixels(&wire);
    assert_eq!(&lines[(120 * w + 160) * 3..(120 * w + 160) * 3 + 3], bg);
    assert!(lines.chunks_exact(3).filter(|p| *p != bg).count() > 1000);
}
#[test]
fn capture_filters_nested_instances_and_a_failed_render_preserves_the_output() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    fs::write(
        dir.join("fixture.json"),
        include_bytes!("../examples/fixture.json"),
    )
    .unwrap();
    let command = |path, ok| {
        run(
            dir,
            &[
                "capture",
                "fixture.json",
                "inspection_fixture",
                "model.png",
                "--occurrence",
                path,
                "--mode",
                "edges",
                "--width",
                "320",
                "--height",
                "240",
            ],
            ok,
        )
    };
    let result = command("upper", true);
    assert_eq!(
        result["result"]["capture"]["occurrences"],
        serde_json::json!(["upper/disc", "upper/nest"])
    );
    let good = fs::read(dir.join("model.png")).unwrap();
    assert!(good.starts_with(b"\x89PNG"));
    command("up", false);
    assert_eq!(fs::read(dir.join("model.png")).unwrap(), good);
}

#[test]
fn cut_capture_measures_native_material_and_preserves_bore_pixels_on_both_sides() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(
        dir.join("plate.json"),
        include_bytes!("../examples/plate.json"),
    )
    .unwrap();
    let args = [
        "capture",
        "plate.json",
        "plate",
        "cut.png",
        "--width",
        "320",
        "--height",
        "240",
        "--view",
        "top",
        "--section",
        "Z=4",
    ];
    let lower = run(dir, &args, true);
    let section = &lower["result"]["capture"]["section"];
    let expected = 6000. - 4. * std::f64::consts::PI * 3.3_f64.powi(2);
    assert!(
        (section["cut_area_by_occurrence_mm2"]["plate"]
            .as_f64()
            .unwrap()
            - expected)
            .abs()
            < 1e-6
    );
    assert_eq!(section["cut_faces"], 1);
    assert_eq!(section["keep"], "lower");
    let path = dir.join("cut.png");
    let (_, front) = pixels(&fs::read(&path).unwrap());
    let mut inv = args.to_vec();
    inv.push("--keep-higher");
    let upper = run(dir, &inv, true);
    assert_eq!(upper["result"]["capture"]["section"]["keep"], "higher");
    let good = fs::read(&path).unwrap();
    let (_, back) = pixels(&good);
    let middle = (120 * 320 + 160) * 3;
    assert_ne!(&front[middle..middle + 3], &back[middle..middle + 3]);
    for (x, y) in [(51, 66), (51, 174), (269, 66), (269, 174)] {
        let i = (y * 320 + x) * 3;
        assert_eq!(&front[i..i + 3], &front[0..3]);
        assert_eq!(&back[i..i + 3], &back[0..3]);
    }
    for value in ["z=40", "T=4", "z=nan", "z=0.2e890"] {
        let mut invalid = args;
        *invalid.last_mut().unwrap() = value;
        run(dir, &invalid, false);
        assert_eq!(fs::read(&path).unwrap(), good);
    }
}

#[test]
fn cut_capture_distinguishes_a_mating_face_from_an_interior_cut() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let design = serde_json::json!({"format":"cadex/1","units":"mm",
      "parts":[{"id":"pad","features":[{"id":"stock","op":"box","size":[10,10,4]}]}],
      "assemblies":[{"id":"stack","instances":[{"id":"lower","ref":"pad"},{"id":"upper","ref":"pad","translation":[0,0,4]}]}]});
    fs::write(dir.join("stack.json"), serde_json::to_vec(&design).unwrap()).unwrap();
    let inspect = |at| {
        run(
            dir,
            &[
                "capture",
                "stack.json",
                "stack",
                "p.png",
                "--width",
                "128",
                "--height",
                "128",
                "--section",
                at,
            ],
            true,
        )["result"]["capture"]
            .clone()
    };
    let contact = inspect("z=4");
    assert_eq!(contact["occurrences"], serde_json::json!(["lower"]));
    assert_eq!(contact["section"]["cut_faces"], 0);
    let interior = inspect("z=6");
    assert_eq!(
        interior["occurrences"],
        serde_json::json!(["lower", "upper"])
    );
    let areas = &interior["section"]["cut_area_by_occurrence_mm2"];
    assert_eq!(areas.as_object().unwrap().len(), 1);
    assert!((areas["upper"].as_f64().unwrap() - 100.).abs() < 1e-8);
}

#[test]
fn a_stepped_part_keeps_the_exposed_shelf_out_of_new_cut_material() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let design = serde_json::json!({"format":"cadex/1","units":"mm","parts":[{"id":"step","features":[
        {"id":"stock","op":"extrude","plane":"XZ","length":-10,
         "profile":[[0,0],[20,0],[20,8],[10,8],[10,4],[0,4]]}
    ]}]});
    fs::write(dir.join("step.json"), serde_json::to_vec(&design).unwrap()).unwrap();
    let native = run(
        dir,
        &[
            "section",
            "step.json",
            "step",
            "--point",
            "0",
            "0",
            "4",
            "--normal",
            "0",
            "0",
            "1",
        ],
        true,
    );
    let cut = &native["result"]["occurrences"][0];
    assert_eq!(cut["status"], "cut_and_coplanar");
    assert!((cut["area_mm2"].as_f64().unwrap() - 100.).abs() < 1e-7);
    for extra in [None, Some("--keep-higher")] {
        let mut args = vec![
            "capture",
            "step.json",
            "step",
            "step.png",
            "--width",
            "320",
            "--height",
            "240",
            "--view",
            if extra.is_some() { "bottom" } else { "top" },
            "--section",
            "z=4",
        ];
        if let Some(flag) = extra {
            args.push(flag);
        }
        let captured = run(dir, &args, true);
        let area = captured["result"]["capture"]["section"]["cut_area_by_occurrence_mm2"]["step"]
            .as_f64()
            .unwrap();
        assert!(
            (area - 100.).abs() < 1e-7,
            "Expected the 100 mm² interior on each side, got {area}"
        );
        let (width, rgb) = pixels(&fs::read(dir.join("step.png")).unwrap());
        let pixel = |x: usize| &rgb[(120 * width + x) * 3..(120 * width + x) * 3 + 3];
        let cut_tint = [201, 168, 136];
        if extra.is_none() {
            assert_ne!(
                pixel(80),
                cut_tint,
                "Exposed shelf was painted as freshly cut material"
            );
            assert_ne!(pixel(80), pixel(0), "Exposed shelf disappeared");
            assert_eq!(
                pixel(240),
                cut_tint,
                "Interior at x=16 mm lost its cut tint"
            );
        } else {
            assert_eq!(
                pixel(160),
                cut_tint,
                "Underside of the retained upper piece must show its section"
            );
        }
    }
}
