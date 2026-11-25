"""Exercise the offline XY-stage controls in Chrome. Requires Playwright, NumPy and Pillow.

Run with --exe PATH --out DIRECTORY. An independent older CADex build may supply
--reference-exe for the native tree rebuilds and the un-driven comparison image.
"""

import argparse
from concurrent.futures import ThreadPoolExecutor
from hashlib import sha256
from io import BytesIO
import json
from pathlib import Path
import subprocess
import tempfile

import numpy as np
from PIL import Image
from playwright.sync_api import sync_playwright


REPO = Path(__file__).resolve().parents[1]
STATES = [
    ("home", 0, 0),
    ("quarter-x", 0.25, 0),
    ("half-x", 0.5, 0),
    ("reverse-quarter-x", 0.25, 0),
    ("quarter-y", 0, 0.25),
    ("compound", 27.375, 13.125),
    ("maximum", 60, 40),
    ("x-min-y-max", 0, 40),
    ("x-max-y-min", 60, 0),
    ("reset", 0, 0),
]


def cli(exe, *args):
    result = subprocess.run([exe, *map(str, args)], capture_output=True)
    reply = json.loads(result.stdout)
    if result.returncode or not reply["ok"]:
        raise RuntimeError(f"{args}: {reply}")
    return reply["result"]


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def dump(path, value):
    path.write_text(json.dumps(value, indent=2, allow_nan=False) + "\n", encoding="utf-8")


def native_state(exe, template, folder, state):
    name, x, y = state
    design = json.loads(template)
    design["parameters"].update(x_position=x, y_position=y)
    path = folder / (name + ".json")
    dump(path, design)
    tree = cli(exe, "tree", path, "xy_stage")["objects"]["xy_stage"]
    matrices = {
        row["path"]: np.array(row["world_transform"]).reshape((4, 4))
        for row in tree["occurrences"] if row["kind"] == "part"
    }
    assert len(matrices) == tree["leaf_count"] == 22
    return name, matrices


def vertex_deltas(home, posed):
    assert home.keys() == posed.keys()
    return {
        path: (matrix @ np.linalg.inv(home[path])).ravel().tolist()
        for path, matrix in posed.items()
    }


# Compare the render/picking vertex array to independently rebuilt Rust placements.
# The source mesh has fixed topology: checking indexed points detects even a full
# permutation of a rotationally symmetric wheel's locations.
CHECK_MESH = """({deltas, dials}) => {
    const perPath = {}, dialPoints = {};
    for (const {path, mesh_range: [start, end]} of data.occurrences) {
        const m = deltas[path];
        let maxError = 0, closest = Infinity;
        for (let i = start; i < end; i++) {
            const home = data.vertices[i];
            const actual = vertices[i].map((v, k) => v * radius + center[k]);
            const expected = [0, 1, 2].map(k =>
                m[k*4] * home[0] + m[k*4+1] * home[1] + m[k*4+2] * home[2] + m[k*4+3]);
            maxError = Math.max(maxError, Math.hypot(...actual.map((v,k) => v - expected[k])));
            if (dials[path]) {
                const distance = Math.hypot(...home.map((v,k) => v - dials[path][k]));
                if (distance < closest) {
                    closest = distance;
                    dialPoints[path] = {mesh_index: i, home_mm: home, displayed_mm: actual,
                        distance_to_index_bore_centre_mm: distance};
                }
            }
        }
        perPath[path] = {mesh_vertices: end - start, maximum_error_mm: maxError};
    }
    return {occurrences: perPath, dial_witnesses: dialPoints};
}"""


def open_offline(context, path, renderer, errors):
    page = context.new_page()
    page.on("pageerror", lambda exc: errors.append(str(exc)))
    page.on("request", lambda request: errors.append(request.url)
            if request.url.startswith(("http://", "https://", "ws://", "wss://")) else None)
    page.goto(path.as_uri())
    page.wait_for_selector("#viewport[data-ready=true]")
    assert page.locator("#viewport").get_attribute("data-renderer") == renderer
    return page


def set_position(page, driver, value):
    control = page.locator(f'input[type=number][data-motion-driver="{driver}_position"]')
    control.fill(str(value))
    control.press("Tab")


def next_frame(page):
    page.evaluate("() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)))")


def mesh_result(page, matrices, home):
    # This center is the dedicated zero-index hole in each wheel end, not one of
    # the ten equally spaced graduations. The closest real mesh point is on its rim.
    dials = {p: (home[p] @ [-22, 7.5, 0, 1])[:3].tolist()
             for p in ("spindle", "slide/upper/spindle")}
    actual = page.evaluate(CHECK_MESH, {"deltas": vertex_deltas(home, matrices), "dials": dials})
    rows = actual["occurrences"]
    assert set(rows) == set(matrices)
    for path, row in rows.items():
        assert row["mesh_vertices"] > 3 and row["maximum_error_mm"] < 0.00001, (path, row)
    for path, point in actual["dial_witnesses"].items():
        assert abs(point["distance_to_index_bore_centre_mm"] - 0.6) < 0.001, (path, point)
    return actual


def camera_image(page):
    # Common physical target and span let native and interactive views use different
    # model-space normalizations while preserving one orthographic projection.
    page.bring_to_front()
    page.evaluate("""() => {
        framed = false; yaw = -Math.PI / 3; pitch = 0.52;
        target = [75, 0, 36].map((v, k) => (v - center[k]) / radius);
        zoom = 1; halfSpan = 105 / radius; perspective = false; schedule();
    }""")
    next_frame(page)
    clip = page.locator("#viewport").bounding_box()
    png = page.screenshot(clip=clip, style="#stage > :not(#viewport) {visibility: hidden !important;}")
    return Image.open(BytesIO(png)).convert("RGB")


def different_pixels(a, b):
    a = np.asarray(a, dtype=np.int16)
    b = np.asarray(b, dtype=np.int16)
    return int(np.count_nonzero(np.max(np.abs(a - b), axis=2) > 12))


def dial_rotation(record, path, home):
    witness = record["dial_witnesses"][path]
    centre = (home[path] @ [-22, 0, 0, 1])[:3]
    axis = home[path][:3, 0]
    installed = np.asarray(witness["home_mm"]) - centre
    displayed = np.asarray(witness["displayed_mm"]) - centre
    angle = np.degrees(np.arctan2(axis @ np.cross(installed, displayed), installed @ displayed))
    assert abs(angle + 90) < 1e-8, (path, angle)
    return float(angle)


def qualify_browser(playwright, chrome, mode, viewer, reference, poses, output):
    args = (["--use-gl=angle", "--use-angle=swiftshader", "--enable-unsafe-swiftshader"]
            if mode == "webgl2" else ["--disable-webgl"])
    with playwright.chromium.launch(executable_path=chrome, args=args) as browser:
        context = browser.new_context(offline=True, viewport={"width": 1120, "height": 780})
        errors = []
        page = open_offline(context, viewer, mode, errors)
        page.locator("#motion-open").click()
        assert page.locator("#motion-panel").is_visible()
        assert page.locator("input[type=number][data-motion-driver]").count() == 2
        home_image = camera_image(page)
        records = {}
        for name, x, y in STATES:
            if name == "reset":
                page.locator("#motion-reset").click()
            elif name != "home":
                set_position(page, "x", x)
                set_position(page, "y", y)
            next_frame(page)
            record = mesh_result(page, poses[name], poses["home"])
            records[name] = record
            if name == "compound":
                moved = camera_image(page)
                moved.save(output / f"{mode}-posed.png")
                page.screenshot(path=output / f"{mode}-controls.png")
            if name == "reset":
                returned = camera_image(page)
                assert different_pixels(returned, home_image) < 20
        rotations = {
            "X": dial_rotation(records["quarter-x"], "spindle", poses["home"]),
            "Y": dial_rotation(records["quarter-y"], "slide/upper/spindle", poses["home"]),
        }
        # Exercise native range controls with users' keyboard actions at both stops.
        for driver, limit in [("x", 60), ("y", 40)]:
            slider = page.locator(f'input[type=range][data-motion-driver="{driver}_position"]')
            slider.focus()
            slider.press("End")
            slider.press("ArrowRight")
            assert float(slider.input_value()) == limit
        next_frame(page)
        mesh_result(page, poses["maximum"], poses["home"])
        for driver in ("x", "y"):
            slider = page.locator(f'input[type=range][data-motion-driver="{driver}_position"]')
            slider.press("Home")
            slider.press("ArrowLeft")
            assert float(slider.input_value()) == 0
        next_frame(page)
        mesh_result(page, poses["home"], poses["home"])
        for driver, bad in [("x", 60.1), ("y", -0.1)]:
            set_position(page, driver, bad)
            field = page.locator(f'input[type=number][data-motion-driver="{driver}_position"]')
            assert float(field.input_value()) == 0, (driver, field.input_value())
        mesh_result(page, poses["home"], poses["home"])
        still = open_offline(context, reference, mode, errors)
        native = camera_image(still)
        native.save(output / f"{mode}-rust-reference.png")
        changed = different_pixels(home_image, moved)
        mismatch = different_pixels(native, moved)
        assert changed > 1000 and mismatch < 0.01 * changed, (mode, mismatch, changed)
        assert not errors, errors
        raw_delta = np.any(np.asarray(native) != np.asarray(moved), axis=2)
        return {"browser": browser.version, "renderer": mode, "poses": records,
                "dial_rotation_for_0_25_mm_deg": rotations,
                "rejected_typed_inputs_mm": {"x": 60.1, "y": -0.1},
                "exact_rgb_mismatches_from_rust_image": int(np.count_nonzero(raw_delta)),
                "keyboard_stops": "0/60 mm X and 0/40 mm Y",
                "changed_pixels_from_home": changed, "different_pixels_from_rust_image": mismatch,
                "compared_pixels": native.width * native.height, "network_or_page_errors": errors}


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--exe", type=Path, required=True)
    p.add_argument("--reference-exe", type=Path)
    p.add_argument("--project", type=Path, default=REPO / "examples/xy-stage.json")
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--chrome", default="C:/Program Files/Google/Chrome/Application/chrome.exe")
    args = p.parse_args()
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    exe = args.exe.resolve()
    oracle = (args.reference_exe or exe).resolve()
    project = args.project.resolve()
    viewer = out / "X60-motion.html"
    template = project.read_bytes()
    cli(exe, "export", project, "xy_stage", viewer)
    with tempfile.TemporaryDirectory(prefix="cadex-motion-") as tmp:
        folder = Path(tmp)
        with ThreadPoolExecutor(max_workers=3) as pool:
            poses = dict(pool.map(lambda state: native_state(oracle, template, folder, state), STATES))
        reference = folder / "static-compound.html"
        cli(oracle, "export", folder / "compound.json", "xy_stage", reference)
        report = {"project_sha256": digest(project), "viewer_sha256": digest(viewer),
                  "executable_sha256": digest(exe), "reference_executable_sha256": digest(oracle),
                  "static_rust_export_sha256": digest(reference),
                  "drivers_mm": {name: {"x": x, "y": y} for name, x, y in STATES}}
        with sync_playwright() as playwright:
            for mode in ("webgl2", "canvas2d"):
                report[mode] = qualify_browser(playwright, args.chrome, mode, viewer,
                                               reference, poses, out)
        assert template == project.read_bytes()
        dump(out / "qualification.json", report)
        print(json.dumps({mode: {k: v for k, v in report[mode].items() if k != "poses"}
                          for mode in ("webgl2", "canvas2d")}, indent=2))


if __name__ == "__main__":
    main()
