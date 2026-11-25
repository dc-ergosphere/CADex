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
