// Chrome qualification for both static exports and the live editing server.
// Node 20 needs --experimental-websocket. An optional CADEX_SCREENSHOTS
// directory receives full-size PNG captures and their measured differences.
import assert from "node:assert/strict";
import { execFile, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdir, mkdtemp, readFile, realpath, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { setTimeout as wait } from "node:timers/promises";
import { pathToFileURL } from "node:url";
import { promisify } from "node:util";
import { inflateSync } from "node:zlib";
import { coplanarProof } from "./browser-coplanar.mjs";
import { explodedOffline, explodedLive } from "./browser-exploded.mjs";
import { materialProof } from "./browser-material.mjs";

const tempRoot = await realpath(tmpdir());
const workspace = await mkdtemp(join(tempRoot, "cadex-browser-qa-"));
const browser = process.env.BROWSER_EXE || "C:/Program Files/Google/Chrome/Application/chrome.exe";
const cadex = resolve(process.env.CADEX_EXE || "target/debug/cadex.exe");
const captures = process.env.CADEX_SCREENSHOTS;
const renderer = process.env.CADEX_VIEWER_RENDERER || "webgl2";
assert.ok(["webgl2", "canvas2d"].includes(renderer));
const results = { renderer, changed_pixels: {} };
const run = promisify(execFile);
let chrome, connection, captureFailure;
const servers = [];

async function until(label, fn) {
    for (let i = 0; i < 100; i++) {
        const value = await fn();
        if (value) return value;
        await wait(150);
    }
    throw Error("Timed out waiting for " + label);
}

async function cli(args) {
    const { stdout } = await run(cadex, args, { windowsHide: true, maxBuffer: 128 * 1024 * 1024, timeout: 120000 });
    const reply = JSON.parse(stdout);
    assert.equal(reply.ok, true, stdout);
    return reply.result;
}

// Decode Chrome's 8-bit RGB/RGBA PNG scanlines independently of the viewer.
// Compositor screenshots work with both GPU-backed and software-only canvases.
function pixels(png) {
    assert.equal(png.readUInt32BE(0), 0x89504e47);
    const width = png.readUInt32BE(16),
        height = png.readUInt32BE(20);
    assert.equal(png[24], 8);
    assert.ok([2, 6].includes(png[25]));
    assert.equal(png[28], 0);
    const channels = png[25] === 2 ? 3 : 4;
    const chunks = [];
    for (let i = 8; i < png.length; ) {
        const count = png.readUInt32BE(i);
        if (png.toString("ascii", i + 4, i + 8) === "IDAT") chunks.push(png.subarray(i + 8, i + 8 + count));
        i += 12 + count;
    }
    const raw = inflateSync(Buffer.concat(chunks)),
        stride = width * channels;
    const rgb = Buffer.alloc(height * stride);
    for (let row = 0; row < height; row++) {
        const filter = raw[row * (stride + 1)];
        assert.ok(filter <= 4);
        for (let column = 0; column < stride; column++) {
            const i = row * stride + column;
            const left = column >= channels ? rgb[i - channels] : 0;
            const up = row ? rgb[i - stride] : 0;
            const corner = row && column >= channels ? rgb[i - stride - channels] : 0;
            let predictor = 0;
            if (filter === 1) predictor = left;
            if (filter === 2) predictor = up;
            if (filter === 3) predictor = (left + up) >> 1;
            if (filter === 4) {
                const p = left + up - corner,
                    a = Math.abs(p - left),
                    b = Math.abs(p - up),
                    c = Math.abs(p - corner);
                predictor = a <= b && a <= c ? left : b <= c ? up : corner;
            }
            rgb[i] = raw[row * (stride + 1) + column + 1] + predictor;
        }
    }
    return { width, height, channels, rgb };
}

// Evaluate only the central viewport so buttons/labels cannot pass an image test.
function changed(a, b, dx = 0, dy = 0) {
    assert.equal(a.width, b.width);
    assert.equal(a.height, b.height);
    let count = 0;
    for (let y = Math.floor(a.height * 0.25); y < a.height * 0.75; y++) {
        for (let x = Math.floor(a.width * 0.25); x < a.width * 0.75; x++) {
            const i = (y * a.width + x) * a.channels,
                j = ((y + dy) * b.width + x + dx) * b.channels;
            if (
                Math.abs(a.rgb[i] - b.rgb[j]) > 10 ||
                Math.abs(a.rgb[i + 1] - b.rgb[j + 1]) > 10 ||
                Math.abs(a.rgb[i + 2] - b.rgb[j + 2]) > 10
            )
                count++;
        }
    }
    return count;
}

function compare(name, a, b, minimum) {
    const count = changed(a, b);
    results.changed_pixels[name] = count;
    assert.ok(count >= minimum, name + " changed only " + count + " pixels");
}

try {
    if (captures) await mkdir(captures, { recursive: true });
    const html = join(workspace, "fixture.html");
    await cli(["export", "examples/fixture.json", "inspection_fixture", html]);
    const profile = join(workspace, "chrome");
    chrome = spawn(
        browser,
        [
            "--headless=new",
            "--no-first-run",
            "--disable-extensions",
            "--disable-background-networking",
            "--remote-debugging-port=0",
            "--window-size=1280,832",
            "--user-data-dir=" + profile,
            ...(renderer === "webgl2"
                ? ["--use-gl=angle", "--use-angle=swiftshader", "--enable-unsafe-swiftshader"]
                : ["--disable-webgl"]),
            "about:blank",
        ],
        { windowsHide: true, stdio: "ignore" },
    );
    const info = await until("Chrome debugging port", () =>
        readFile(join(profile, "DevToolsActivePort"), "utf8").catch(() => null),
    );
    const port = info.split("\n")[0].trim();
    const tab = await until("Chrome page", async () =>
        (await (await fetch("http://127.0.0.1:" + port + "/json/list")).json()).find((t) => t.type === "page"),
    );
    connection = new WebSocket(tab.webSocketDebuggerUrl);
    await once(connection, "open");
    const pending = new Map(),
        exceptions = [],
        offlineRequests = [];
    let counter = 0,
        offline = false;
    connection.onmessage = ({ data }) => {
        const p = JSON.parse(data);
        if (pending.has(p.id)) {
            pending.get(p.id)(p);
            pending.delete(p.id);
        }
        if (p.method === "Runtime.exceptionThrown")
            exceptions.push(p.params.exceptionDetails.exception?.description ?? p.params.exceptionDetails.text);
        if (offline && p.method === "Network.requestWillBeSent" && /^https?:/.test(p.params.request.url))
            offlineRequests.push(p.params.request.url);
    };
    async function call(method, params = {}) {
        const id = ++counter;
        let timer;
        try {
            const response = new Promise((done, fail) => {
                pending.set(id, done);
                timer = setTimeout(() => fail(Error("Chrome did not answer " + method)), 20000);
            });
            connection.send(JSON.stringify({ id, method, params }));
            const packet = await response;
            if (packet.error) throw Error(packet.error.message);
            return packet.result;
        } finally {
            clearTimeout(timer);
            pending.delete(id);
        }
    }
    async function evaluate(expression) {
        const { result, exceptionDetails } = await call("Runtime.evaluate", {
            expression,
            returnByValue: true,
            awaitPromise: true,
        });
        if (exceptionDetails) throw Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
        return result.value;
    }
    async function screenshot(name) {
        await evaluate("new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(()=>r(true))))");
        const { data } = await call("Page.captureScreenshot", { format: "png", fromSurface: true });
        const png = Buffer.from(data, "base64");
        if (captures && name) await writeFile(join(captures, name + ".png"), png);
        return pixels(png);
    }
    captureFailure = () => screenshot("failure");
    async function center(selector) {
        const q = JSON.stringify(selector);
        return evaluate(
            "(()=>{const e=document.querySelector(" +
                q +
                "); if(!e) return null; const b=e.getBoundingClientRect();return b.width&&b.height ? {x:Math.round(b.x+b.width/2),y:Math.round(b.y+b.height/2)}:null})()",
        );
    }
    async function clickAt(pt) {
        await call("Input.dispatchMouseEvent", {
            type: "mousePressed",
            ...pt,
            button: "left",
            buttons: 1,
            clickCount: 1,
        });
        await call("Input.dispatchMouseEvent", {
            type: "mouseReleased",
            ...pt,
            button: "left",
            buttons: 0,
            clickCount: 1,
        });
    }
    async function click(selector) {
        const pt = await center(selector);
        assert.ok(pt, "No visible control " + selector);
        await clickAt(pt);
    }
    async function select(selector, value) {
        const q = JSON.stringify(selector),
            v = JSON.stringify(value);
        assert.ok(
            await evaluate(
                "(()=>{const el=document.querySelector(" +
                    q +
                    ");el.value=" +
                    v +
                    ";el.dispatchEvent(new Event('change',{bubbles:true}));return el.value===" +
                    v +
                    "})()",
            ),
            "Missing option " + value,
        );
    }
    async function drag(pt, dx, dy, button = "left") {
        const buttons = button === "left" ? 1 : 2;
        await call("Input.dispatchMouseEvent", { type: "mousePressed", ...pt, button, buttons, clickCount: 1 });
        for (let s = 1; s <= 4; s++)
            await call("Input.dispatchMouseEvent", {
                type: "mouseMoved",
                button,
                buttons,
                x: pt.x + (dx * s) / 4,
                y: pt.y + (dy * s) / 4,
            });
        await call("Input.dispatchMouseEvent", {
            type: "mouseReleased",
            x: pt.x + dx,
            y: pt.y + dy,
            button,
            buttons: 0,
            clickCount: 1,
        });
    }
    async function navigate(url) {
        await call("Page.navigate", { url });
        const exact = JSON.stringify(new URL(url).href);
        await until("viewer " + renderer + " at " + url, () => {
            assert.deepEqual(exceptions, [], "Viewer failed to initialize");
            return evaluate(
                "location.href===" + exact + " && document.querySelector('#viewport')?.dataset.ready==='true'",
            ).catch(() => false);
        });
        assert.equal(await evaluate("document.querySelector('#viewport').dataset.renderer"), renderer);
    }
    async function panel(open) {
        const visible = await center("#objects-panel");
        if (Boolean(visible) !== open) await click("#objects-open");
    }
    async function dimensionPanel(open) {
        const visible = await center("#dimensions-panel");
        if (Boolean(visible) !== open) await click("#dimensions-open");
    }
    async function dimensionLabels(source) {
        await evaluate("new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)))");
        return evaluate(`[...document.querySelectorAll('.cad-dimension[data-source="${source}"]')].map(e => e.dataset.label)`);
    }
    async function worldPoint(point) {
        return evaluate(`(() => {
            const c = document.querySelector('#viewport'), b = c.getBoundingClientRect();
            const p = project(local(${JSON.stringify(point)}), camera());
            return {x: b.x + p[0] * b.width / c.width, y: b.y + p[1] * b.height / c.height};
        })()`);
    }
    async function mode(value) {
        const id = "[data-render-mode='" + value + "']";
        await click(id);
        assert.equal(
            await evaluate("document.querySelector(" + JSON.stringify(id) + ").getAttribute('aria-pressed')"),
            "true",
        );
    }
    async function live(project, object) {
        const child = spawn(cadex, ["watch", project, object, "--port", "0"], { windowsHide: true });
        servers.push(child);
        const lines = createInterface({ input: child.stdout });
        const [line] = await once(lines, "line", { signal: AbortSignal.timeout(20000) });
        const { url, revision } = JSON.parse(line).result;
        await navigate(url);
        return { url, revision };
    }
    async function nativePick(project, object, url, pt) {
        await clickAt(pt);
        const record = await until(
            "live server face selection",
            async () => (await (await fetch(url + "/selection")).json()).selection,
        );
        assert.equal(record.point_mm.length, 3);
        const shape = await cli([
            "surface",
            project,
            object,
            ...record.point_mm.map(String),
            "--occurrence",
            record.occurrence,
        ]);
        const face = shape.matches.find((m) => m.face_index === record.face_index);
        assert.ok(face, "Picked triangle did not resolve to the indicated native face");
        return { record, face };
    }
    await Promise.all([call("Page.enable"), call("Runtime.enable"), call("Network.enable")]);
    await call("Emulation.setDeviceMetricsOverride", { width: 1280, height: 832, deviceScaleFactor: 1, mobile: false });
    await call("Network.emulateNetworkConditions", {
        offline: true,
        latency: 0,
        downloadThroughput: 0,
        uploadThroughput: 0,
    });
    offline = true;
    await navigate(pathToFileURL(html).href);
    results.chrome = (await call("Browser.getVersion")).product;
    if (renderer === "webgl2")
        results.adapter = await evaluate(
            "(()=>{const g=document.querySelector('#viewport').getContext('webgl2'); const ext=g.getExtension('WEBGL_debug_renderer_info');return ext?g.getParameter(ext.UNMASKED_RENDERER_WEBGL):g.getParameter(g.RENDERER)})()",
        );
    await panel(false);
    await mode("solid");
    await select("#view", "iso");
    await click("#fit");
    const sizes = await dimensionLabels("overall");
    assert.equal(sizes.length, 3);
    assert.ok(sizes.includes("X 100 mm") && sizes.includes("Y 60 mm"));
    const position = () => evaluate("document.querySelector('.dimension-label text').getAttribute('x')");
    const isoPosition = await position();
    await drag(await center("#viewport"), 61, 17);
    assert.deepEqual(await dimensionLabels("overall"), sizes, "Orbit changed the measured dimensions");
    assert.notEqual(await position(), isoPosition, "Orbit left dimensions fixed to the screen");
    await select("#view", "iso");
    await click("#fit");
    await dimensionPanel(true);
    await select("#dimension-sheet", "pin_sheet");
    await select("#dimension-occurrence", "pin_R");
    const drawingLabels = await dimensionLabels("drawing");
    assert.ok(drawingLabels.some(text => /1\.90?.*0\.02/.test(text)), "Head thickness or its tolerance is missing");
    await screenshot("fixture-drawing-dimensions");
    await panel(true);
    await click("[data-visible='pin_R']");
    assert.equal(await evaluate("document.querySelector('#dimension-occurrence').value"), "pin_L");
    await click("[data-visible='pin_L']");
    assert.deepEqual(await dimensionLabels("drawing"), [], "Hidden instances retained their drawing dimensions");
    await click("#objects-show-all");
    await dimensionPanel(true);
    await select("#dimension-sheet", "");
    if (await evaluate("document.querySelector('#dimension-overall').checked")) await click("#dimension-overall");
    await dimensionPanel(false);
    assert.deepEqual(await dimensionLabels("overall"), []);
    const shaded = await screenshot("fixture-shaded");
    const pt = await center("#viewport");
    await drag(pt, 95, 40);
    compare("orbit", shaded, await screenshot("fixture-orbited"), 2000);
    await select("#view", "iso");
    await click("#fit");
    await drag(pt, 64, 40, "right");
    const pan = await screenshot("fixture-panned");
    compare("pan", shaded, pan, 2000);
    results.changed_pixels.pan_aligned = changed(shaded, pan, 64, 40);
    assert.ok(
        results.changed_pixels.pan_aligned < results.changed_pixels.pan * 0.35,
        "Pan did not translate visible geometry by the drag distance",
    );
    await click("#fit");
    await call("Input.dispatchMouseEvent", { type: "mouseWheel", ...pt, deltaX: 0, deltaY: -240 });
    compare("zoom", shaded, await screenshot("fixture-zoomed"), 2000);
    await click("#fit");
    results.changed_pixels.reset = changed(shaded, await screenshot());
    assert.ok(results.changed_pixels.reset < 200, "Fit did not restore image framing");
    await mode("edges");
    const edges = await screenshot("fixture-edges");
    compare("edges", shaded, edges, 500);
    await mode("wireframe");
    const wire = await screenshot("fixture-wireframe");
    compare("wireframe", shaded, wire, 2000);
    compare("edges_to_wireframe", edges, wire, 2000);
    await mode("solid");
    await select("#projection", "perspective");
    compare("perspective", shaded, await screenshot(), 500);
    await select("#projection", "orthographic");
    await select("#view", "top");
    const top = await screenshot("fixture-top");
    await clickAt(pt);
    assert.match(await evaluate("document.querySelector('#occurrence').textContent"), /upper\/disc/);
    await panel(true);
    const ids = await evaluate("[...document.querySelectorAll('[data-visible]')].map(e=>e.dataset.visible).sort()");
    assert.deepEqual(ids, ["base", "pin_L", "pin_R", "upper/disc", "upper/nest"]);
    await screenshot("fixture-occurrences");
    await click("[data-visible='upper/disc']");
    await panel(false);
    compare("hide_disc", top, await screenshot("fixture-hidden-disc"), 500);
    await clickAt(pt);
    assert.match(await evaluate("document.querySelector('#occurrence').textContent"), /upper\/nest/);
    await panel(true);
    await click("[data-isolate='pin_L']");
    assert.deepEqual(
        await evaluate("[...document.querySelectorAll('[data-visible]:checked')].map(e=>e.dataset.visible)"),
        ["pin_L"],
    );
    await panel(false);
    await click("#fit");
    await clickAt(pt);
    assert.match(await evaluate("document.querySelector('#occurrence').textContent"), /pin_L/);
    await screenshot("fixture-isolated-pin");
    await panel(true);
    await click("#objects-show-all");
    assert.equal(await evaluate("document.querySelectorAll('[data-visible]:checked').length"), 5);
    if (renderer === "webgl2") {
        const gearProject = "examples/gear_train.json";
        const gearHtml = process.env.CADEX_GEAR_HTML || join(workspace, "gear-train.html");
        if (!process.env.CADEX_GEAR_HTML) await cli(["export", gearProject, "train", gearHtml]);
        await navigate(pathToFileURL(resolve(gearHtml)).href);
        await panel(false);
        await mode("edges");
        await select("#view", "iso");
        await click("#fit");
        await screenshot("gear-train");
        await panel(true);
        await click("[data-isolate='input_gear']");
        await panel(false);
        await select("#view", "front");
        await click("#fit");
        const centre = await center("#viewport");
        const width = await evaluate("document.querySelector('#viewport').clientWidth");
        // Aim just to the right of the gap between the two foremost teeth.
        // The chosen ray meets the working flank near its reference circle.
        await clickAt({ x: centre.x + Math.round(width * 0.034), y: centre.y });
        assert.match(await evaluate("document.querySelector('#occurrence').textContent"), /input_gear.*driver/);
        const faceIndex = await evaluate("Number(document.querySelector('#face-index').textContent.match(/\\d+/)[0])");
        const point = await evaluate(
            "document.querySelector('#coords').textContent.replace(/mm$/,'').split(',').map(Number)",
        );
        const native = await cli(["surface", gearProject, "train", ...point.map(String), "--occurrence", "input_gear"]);
        const flank = native.matches.find((f) => f.face_index === faceIndex);
        assert.ok(flank && flank.distance_mm <= 0.025, "Gear pick did not resolve to the native tooth flank");
        const r = Math.hypot(point[0] - 20, point[1] - 35);
        assert.ok(
            r > 13.5 * Math.cos((20 * Math.PI) / 180) && r < 15,
            "Gear pick must lie between the base and addendum circles",
        );
        assert.ok(
            point[2] > 9 && point[2] < 15 && Math.abs(flank.normal[2]) < 1e-6,
            "Gear pick must lie on the side of a tooth",
        );
        const pitch = 13.5,
            alpha = (20 * Math.PI) / 180,
            roll = Math.sqrt((r / (pitch * Math.cos(alpha))) ** 2 - 1);
        const half = Math.PI / 36 - 0.24 / (4 * pitch) + Math.tan(alpha) - alpha - roll + Math.atan(roll);
        const error = Math.abs(Math.atan2(point[1] - 35, point[0] - 20) - ((-80 * Math.PI) / 180 - half));
        assert.ok(error < 0.002, "Picked point misses the independently calculated involute flank");
        results.gear_pick = {
            occurrence: "input_gear",
            part: "driver",
            face_index: faceIndex,
            point_mm: point,
            radius_mm: r,
            native_distance_mm: flank.distance_mm,
            involute_angular_error_deg: (error * 180) / Math.PI,
        };
        await screenshot("gear-tooth-pick");
    }
    const imported = join(workspace, "imported.json"), importedView = join(workspace, "imported.html");
    await cli(["init", imported]);
    await cli(["import-step", imported, "jig", "tests/fixtures/freecad-nested.step"]);
    await cli(["export", imported, "jig", importedView]);
    await navigate(pathToFileURL(importedView).href);
    assert.equal((await dimensionLabels("overall")).length, 3);
    assert.equal(await evaluate("document.querySelector('#dimension-sheet').disabled"), true);
    await panel(true);
    await click("[data-isolate='Front/Left']");
    await panel(false);
    await click("#fit");
    const leafExtents = await dimensionLabels("overall");
    assert.deepEqual(leafExtents.map(text => Number(text.split(" ")[1])).sort((a, b) => a - b), [2, 3, 7]);
    await navigate(pathToFileURL(html).href + "#section=z,2,higher");
    await call("Emulation.setDeviceMetricsOverride", { width: 360, height: 640, deviceScaleFactor: 1, mobile: false });
    await click("#section-open");
    assert.deepEqual(
        await evaluate("[document.querySelector('#section-axis').value, document.querySelector('#section-position').valueAsNumber, document.querySelector('#section-reverse').checked]"),
        ["2", 2, true],
    );
    assert.match(await evaluate("document.querySelector('#section-summary').textContent"), /^[1-9]\d* intersected/);
    const sectionFits = await evaluate(`["section-open", "section-slide", "section-link"].every(id => {
        const r = document.getElementById(id).getBoundingClientRect();
        return r.width > 0 && r.left >= 0 && r.right <= innerWidth && r.top >= 0 && r.bottom <= innerHeight;
    })`);
    assert.ok(sectionFits, "Handheld section controls extend outside the viewport");
    await screenshot("offline-handheld-section");
    await evaluate("location.hash = 'section=z,3,lower'");
    await until("changed section link", () => evaluate("document.querySelector('#section-position').valueAsNumber === 3 && !document.querySelector('#section-reverse').checked"));
    await click("#section-close");
    await call("Emulation.setDeviceMetricsOverride", { width: 1280, height: 832, deviceScaleFactor: 1, mobile: false });
    assert.deepEqual(offlineRequests, [], "Static export attempted external requests while offline");
    results.coplanar = await coplanarProof({ workspace, cli, navigate, evaluate, mode, select, click, clickAt, worldPoint, screenshot });
    const serviceProject=await explodedOffline({workspace,cli,navigate,evaluate,mode,select,click,clickAt,worldPoint,screenshot,compare,results});
    results.material = await materialProof({ workspace, cli, navigate, evaluate, mode, select, click, panel, worldPoint, screenshot });
    assert.deepEqual(offlineRequests, [], "Section exports attempted an external request");
    offline = false;
    await call("Network.emulateNetworkConditions", {
        offline: false,
        latency: 0,
        downloadThroughput: -1,
        uploadThroughput: -1,
    });

    await explodedLive({source:serviceProject,workspace,cli,live,navigate,evaluate,clickAt,worldPoint,until});
    // The two identical pin definitions have separate world placements. Pick a
    // curved side after orbiting a perspective camera and check the native face.
    const fixture = "examples/fixture.json";
    const fixtureView = await live(fixture, "inspection_fixture");
    await panel(true);
    await click("[data-isolate='pin_L']");
    await panel(false);
    await select("#view", "front");
    await select("#projection", "perspective");
    await click("#fit");
    const pinCenter = await center("#viewport");
    await drag(pinCenter, 26, 8);
    const pin = await nativePick(fixture, "inspection_fixture", fixtureView.url, pinCenter);
    assert.equal(pin.record.part, "locator_pin");
    assert.equal(pin.record.occurrence, "pin_L");
    assert.equal(pin.face.geometry.surface.kind, "cylinder");
    assert.ok(pin.face.distance_mm <= 0.025);
    results.perspective_pick = { ...pin.record, native_distance_mm: pin.face.distance_mm };
    await screenshot("live-perspective-pin");
    await dimensionPanel(true);
    await select("#measure-mode", "diameter");
    await dimensionPanel(false);
    await clickAt(pinCenter);
    assert.ok((await dimensionLabels("measure")).some(text => /5\.98/.test(text)), "Cylindrical measurement missed the pin stem");
    await screenshot("live-pin-diameter");

    // Keep the original live regression: a picked point resolves on the native
    // solid, and a changed width clears the stale pick and refreshes the model.
    const project = join(workspace, "live-plate.json");
    const design = JSON.parse(await readFile("examples/plate.json", "utf8"));
    await writeFile(project, JSON.stringify(design));
    const { url, revision } = await live(project, "plate");
    await panel(false);
    await select("#view", "top");
    const uncutPlate = await screenshot("plate-uncut");
    await click("#section-open");
    await select("#section-axis", "2");
    assert.equal(await evaluate("document.querySelector('#section-summary').textContent"), "1 intersected occurrence");
    await click("#section-close");
    const sectionPlate = await screenshot("plate-z-section");
    compare("plate_section", uncutPlate, sectionPlate, 1200);
    const cssWidth = await evaluate("window.innerWidth");
    const sample = async (point) => {
        const screen = await worldPoint(point);
        const scale = sectionPlate.width / cssWidth;
        const offset = (Math.round(screen.y * scale) * sectionPlate.width + Math.round(screen.x * scale)) * sectionPlate.channels;
        return Array.from(sectionPlate.rgb.subarray(offset, offset + 3));
    };
    const capPixel = await sample([37, 24, 4]);
    const holePixel = await sample([10, 10, 4]);
    assert.ok(capPixel[0] > 175 && capPixel[0] > capPixel[2] + 45, "Section material lacks cap tint: " + capPixel);
    assert.ok(holePixel[0] < 100 && holePixel[2] < 115, "Through bore should show the workspace through the cap: " + holePixel);
    await clickAt(await worldPoint([37, 24, 4]));
    assert.equal(await evaluate("document.querySelector('#selection').hidden"), true, "Picked a native face behind solid cut material");
    await click("#section-open");
    await click("#section-reverse");
    await click("#section-close");
    const retained = await nativePick(project, "plate", url, await worldPoint([37, 24, 8]));
    assert.ok(Math.abs(retained.record.point_mm[2] - 8) < 1e-4);
    await click("#section-open");
    await select("#section-axis", "off");
    await click("#section-close");
    await click("#clear");
    await dimensionPanel(true);
    await select("#dimension-sheet", "plate_detail");
    assert.ok((await dimensionLabels("drawing")).some(text => /6\.60?/.test(text)), "Sheet bore diameter missing");
    await select("#dimension-sheet", "");
    await select("#measure-mode", "parallel");
    await dimensionPanel(false);
    await clickAt(await center("#viewport"));
    await select("#view", "bottom");
    await dimensionLabels("overall");
    await clickAt(await center("#viewport"));
    assert.ok((await dimensionLabels("measure")).some(text => /\b8(?:\.0+)? mm/.test(text)), "Plane spacing should equal plate thickness");
    await dimensionPanel(true);
    await select("#measure-mode", "distance");
    assert.equal(await evaluate("document.querySelector('#measure-snap').checked"), true);
    await dimensionPanel(false);
    await select("#view", "top");
    await click("#fit");
    await dimensionLabels("overall");
    // Pick two points just inside the plate so each ray resolves on the face
    // within the screen-space snap radius of its CAD vertex.
    await clickAt(await worldPoint([0.15, 0.15, 8]));
    await clickAt(await worldPoint([99.85, 0.15, 8]));
    assert.ok((await dimensionLabels("measure")).some(text => /\b100(?:\.0+)? mm/.test(text)), "Vertex-to-vertex span should be 100 mm");
    await dimensionPanel(true);
    await click("#measure-clear");
    assert.deepEqual(await dimensionLabels("measure"), []);
    await click("#measure-snap");
    await dimensionPanel(false);
    await clickAt(await worldPoint([25, 30, 8]));
    await clickAt(await worldPoint([32, 30, 8]));
    assert.ok((await dimensionLabels("measure")).some(text => text.startsWith("≈")), "Surface picks should report approximate distance");
    await dimensionPanel(true);
    await select("#measure-mode", "off");
    await dimensionPanel(false);
    const { record: selection, face } = await nativePick(project, "plate", url, await center("#viewport"));
    assert.equal(selection.part, "plate");
    assert.equal(selection.occurrence, "plate");
    assert.equal(face.geometry.surface.kind, "plane");
    assert.ok(face.distance_mm <= 1e-4);
    results.pick = { ...selection, native_distance_mm: face.distance_mm };
    const before = await screenshot("live-picked-plate");
    await click("#section-open");
    await select("#section-axis", "0");
    await select("#section-position", "33.125");
    assert.equal(await evaluate("document.querySelector('#section-reverse').checked"), true);
    design.parts[0].parameters.width = 140;
    await writeFile(project, JSON.stringify(design));
    await until("140 mm live revision", () =>
        evaluate(
            "document.querySelector('#bounds')?.textContent.includes('140') && document.querySelector('#viewport')?.dataset.ready==='true'",
        ).catch(() => false),
    );
    const refreshed = await (await fetch(url + "/selection")).json();
    assert.notEqual(refreshed.revision, revision);
    assert.equal(refreshed.selection, null);
    assert.deepEqual(
        await evaluate("[document.querySelector('#section-axis').value, document.querySelector('#section-position').valueAsNumber, document.querySelector('#section-reverse').checked, document.querySelector('#section-panel').hidden]"),
        ["0", 33.125, true, false],
        "A live rebuild changed the physical cut coordinate, retained side or open panel",
    );
    await select("#section-axis", "off");
    await click("#section-close");
    assert.deepEqual(await dimensionLabels("measure"), [], "Model reload retained stale manual dimensions");
    assert.ok((await dimensionLabels("overall")).includes("X 140 mm"));
    compare("live_revision", before, await screenshot("live-revised-plate"), 1000);
    await call("Emulation.setDeviceMetricsOverride", { width: 820, height: 640, deviceScaleFactor: 2, mobile: false });
    await select("#view", "top");
    await click("#fit");
    await until("HiDPI render buffer", () =>
        evaluate("document.querySelector('#viewport').width === 2*document.querySelector('#viewport').clientWidth"),
    );
    const hidpi = await nativePick(project, "plate", url, await center("#viewport"));
    assert.ok(
        Math.abs(hidpi.record.point_mm[0] - 70) < 0.3 &&
            Math.abs(hidpi.record.point_mm[1] - 30) < 0.3 &&
            hidpi.face.distance_mm <= 1e-4,
    );
    results.hidpi_pick_mm = hidpi.record.point_mm;
    assert.ok((await dimensionLabels("overall")).includes("X 140 mm"));
    const overlaySize = await evaluate(`(() => {
        const c = document.querySelector('#viewport'), s = document.querySelector('#dimension-overlay');
        return [c.clientWidth, c.clientHeight, s.viewBox.baseVal.width, s.viewBox.baseVal.height];
    })()`);
    assert.deepEqual(overlaySize.slice(2), overlaySize.slice(0, 2), "HiDPI overlay does not match the viewport");
    assert.deepEqual(exceptions, [], "Uncaught browser exceptions");
    if (captures) await writeFile(join(captures, "measurements.json"), JSON.stringify(results, null, 2));
    console.log(JSON.stringify(results, null, 2));
} catch (error) {
    if (captures && captureFailure) await captureFailure().catch(() => {});
    throw error;
} finally {
    connection?.close();
    for (const child of [chrome, ...servers])
        if (child && child.exitCode === null) {
            const stopped = once(child, "exit").catch(() => {});
            child.kill();
            await Promise.race([stopped, wait(1500)]);
        }
    const actual = await realpath(workspace);
    if (dirname(actual) === tempRoot && basename(actual).startsWith("cadex-browser-qa-")) {
        await rm(actual, { recursive: true, force: true, maxRetries: 6, retryDelay: 300 });
    }
}
