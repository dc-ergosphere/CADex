import assert from "node:assert/strict";
import { copyFile, readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

async function checkPrintedPinWitnesses(source, workspace, cli) {
    const svgPath = join(workspace, "pin-service.svg");
    await cli(["export", source, "withdraw_guides", svgPath]);
    const { capture } = await cli([
        "capture",
        source,
        "inspection_fixture",
        join(workspace, "pin-service.png"),
        "--view",
        "front",
        "--explode",
        "withdraw_guides",
    ]);
    const svg = await readFile(svgPath, "utf8");
    assert.match(svg, /mm\s+1:1\s+Sheet/);
    const polylines = Array.from(svg.matchAll(/<polyline points="([^"]+)"[^>]+stroke-width="0\.35"/g), (m) =>
        m[1].split(" ").map((p) => p.split(",").map(Number)),
    );
    // The fixed 100 × 10 mm front silhouette establishes the sheet origin independently of capture.
    const base = polylines.find(
        (p) => p.length === 5 && Math.abs(p[2][0] - p[0][0] - 100) < 1e-6 && Math.abs(p[0][1] - p[2][1] - 10) < 1e-6,
    );
    assert.ok(base, "Missing fixed base rectangle in the printed front view");
    const tips = Array.from(svg.matchAll(/<polygon points="([^ ,]+),([^ ]+)/g), (m) => [Number(m[1]), Number(m[2])]);
    assert.equal(tips.length, 2);
    const printed = tips.map(([u, v]) => [u - base[0][0], base[0][1] - v]);
    for (const [i, b] of capture.exploded.balloons.entries()) {
        assert.equal(b.item, 4);
        assert.ok(b.label_px[1] > b.anchor_px[1], "Positive paper Y puts the label below its tip");
        assert.ok(Math.hypot(b.displayed_mm[0] - printed[i][0], b.displayed_mm[2] - printed[i][1]) < 1e-5);
    }
    return printed;
}

export async function explodedOffline({
    workspace,
    cli,
    navigate,
    evaluate,
    mode,
    select,
    click,
    clickAt,
    worldPoint,
    screenshot,
    compare,
    results,
}) {
    const source = join(workspace, "service.json"),
        html = join(workspace, "service.html");
    await copyFile("examples/fixture.json", source);
    await cli(["apply", source, "examples/fixture-service-views.json"]);
    const printedPinsXZ = await checkPrintedPinWitnesses(source, workspace, cli);
    await cli(["export", source, "inspection_fixture", html]);
    const url = pathToFileURL(html).href;
    await navigate(url + "#explode=lift_disc&scope=upper&separation=50");
    await select("#view", "front");
    await mode("solid");
    const state = () =>
        evaluate(
            "({sheet:activePreset?.drawing,scope:activePreset?.scope,percent:separation,delta:occurrences.get('upper/disc').delta})",
        );
    assert.deepEqual(await state(), { sheet: "lift_disc", scope: "upper", percent: 50, delta: [0, 0, 11] });
    const b = await evaluate("activePreset.balloons[0]");
    const displayed = b.installed_mm.map((x, i) => x + [0, 0, 11][i]);
    await clickAt(await worldPoint(displayed));
    let hit = await evaluate("selected?.record");
    assert.equal(hit.occurrence, b.path);
    assert.ok(Math.abs(hit.point_mm[2] - b.installed_mm[2]) < 0.08);
    const native = await cli([
        "surface",
        source,
        "inspection_fixture",
        ...hit.point_mm.map(String),
        "--occurrence",
        hit.occurrence,
    ]);
    assert.ok(native.matches.some((s) => s.face_index === hit.face_index));
    await click("#clear");
    const loose = await screenshot("service-disc-half");
    if (results.renderer === "webgl2") {
        await evaluate(`new Promise((resolve,reject)=>{
            const ext=canvas.getContext('webgl2').getExtension('WEBGL_lose_context');
            const timer=setTimeout(()=>reject(Error('Context restoration timed out')),8000);
            canvas.addEventListener('webglcontextrestored',()=>{clearTimeout(timer);resolve(true)},{once:true});
            canvas.addEventListener('webglcontextlost',()=>setTimeout(()=>ext.restoreContext(),150),{once:true});
            ext.loseContext();
        })`);
        compare("exploded_context_restore", loose, await screenshot(), 0);
        assert.ok(results.changed_pixels.exploded_context_restore < 300, "Restoring WebGL changed displaced geometry");
    }
    await click("#explode-overlay g[role=button] circle");
    const highlighted = await screenshot("service-disc-selected");
    assert.equal(await evaluate("selected?.record.face_index"), b.face_index);
    assert.equal(await evaluate("occurrences.get('upper/disc').row.getAttribute('aria-current')"), "true");
    assert.equal(await evaluate("document.querySelector('#explode-overlay g').getAttribute('aria-pressed')"), "true");
    compare("service_item_highlight", loose, highlighted, 100);
    await click("#clear");
    await click("#explode-open");
    const id = await evaluate("String(data.explodedViews.findIndex(p=>p.drawing==='withdraw_guides'))");
    await select("#explode-preset", id);
    assert.equal(await evaluate("activePreset.balloons.length"), 2);
    await evaluate("el('explode-scale').value='25';el('explode-scale').dispatchEvent(new Event('input'))");
    assert.deepEqual(await evaluate("occurrences.get('pin_L').delta"), [0, 0, -6.5]);
    assert.ok((await evaluate("el('explode-notes').textContent")).includes("withdraw"));
    await click("#explode-close");
    await click("#dimensions-open");
    await select("#dimension-sheet", "pin_sheet");
    await select("#dimension-occurrence", "pin_L");
    const dimension =
        await evaluate(`(()=>{const shown=visibleDrawingRows[0],atRest=data.dimensions.find(d=>d.id===shown.id);
        return {drawing:shown.drawing,value:shown.value,installed:atRest.value,witness_shift:sub(shown.labelPoint,atRest.labelPoint)};})()`);
    assert.equal(dimension.value, dimension.installed);
    assert.deepEqual(dimension.witness_shift, [0, 0, -6.5]);
    const dimensionUrl = await evaluate("currentViewUrl()");
    const shared = new URLSearchParams(new URL(dimensionUrl).hash.slice(1));
    assert.equal(shared.get("drawing"), "pin_sheet");
    assert.equal(shared.get("drawingOccurrence"), "pin_L");
    assert.ok(shared.has("explode"));
    await navigate(url + "#drawing=pin_sheet&drawingOccurrence=missing");
    assert.equal(await evaluate("visibleDrawingRows.length"), 0);
    assert.equal(await evaluate("el('dimension-link-status').hidden"), false);
    await navigate(dimensionUrl);
    assert.equal(await evaluate("el('dimension-occurrence').value"), "pin_L");
    assert.equal(await evaluate("el('dimensions-panel').hidden"), false);
    assert.ok(await evaluate("visibleDrawingRows.length > 0"));
    await select("#dimension-sheet", "");
    await click("#dimensions-close");
    await navigate(url + "#explode=lift_disc&scope=upper&separation=50");
    await select("#view", "top");
    const discTop = await evaluate(
        "(()=>{const b=nativeOccurrences.get('upper/disc').bounds_mm;return [(b[0]+b[3])/2+2,(b[1]+b[4])/2,b[5]+11]})()",
    );
    await evaluate("setMeasureMode('distance');el('measure-snap').checked=false");
    await clickAt(await worldPoint(discTop));
    await clickAt(await worldPoint([30, 5, 10]));
    const measurement = await evaluate(
        "(()=>{const m=measurements[measurements.length-1],d=displayMeasurement(m);return {owners:m.owners,label:d.label,installed:m.value_mm,shown:Math.hypot(...sub(d.end,d.start))}})()",
    );
    assert.deepEqual(measurement.owners, ["upper/disc", "base"]);
    assert.match(measurement.label, /Installed.*Display/);
    assert.ok(measurement.shown - measurement.installed > 1);
    await evaluate("setMeasureMode('off')");
    const cutZ = discTop[2] - 2;
    await navigate(url + "#explode=lift_disc&scope=upper&separation=50&section=z," + cutZ + ",lower");
    assert.equal(await evaluate("cut.sections.size"), 1);
    assert.equal(await evaluate("[...cut.sections.keys()][0].path"), "upper/disc");
    await screenshot("service-displaced-section");
    await click("#objects-open");
    await click("[data-isolate='upper/disc']");
    await click("#objects-open");
    const extents = await evaluate("dimensionBounds.map((x,i)=>i<3?dimensionBounds[i+3]-x:0).slice(0,3)");
    assert.ok(Math.abs(extents[0] - 23.8) < 0.01 && Math.abs(extents[2] - 8) < 0.01);
    await navigate(url + "#explode=lift_disc&scope=upper&separation=0");
    assert.deepEqual((await state()).delta, [0, 0, 0]);
    await navigate(url + "#clear");
    assert.equal(await evaluate("activePreset"), null);
    const stage = join(workspace, "stage-exploded.html");
    await cli(["export", "examples/xy-stage.json", "xy_stage", stage]);
    await navigate(pathToFileURL(stage).href + "#explode=y_build&scope=slide%2Fupper&separation=100");
    assert.equal(await evaluate("activePreset?.number"), "PS-200");
    const stageOffset = await evaluate("occurrences.get('slide/upper/keeper_left').delta");
    assert.ok(
        Math.abs(stageOffset[0]) < 1e-6 &&
            Math.abs(Math.abs(stageOffset[1]) - 12) < 1e-6 &&
            Math.abs(stageOffset[2] - 28) < 1e-6,
    );
    await screenshot("stage-y-build");
    await click("#explode-open");
    await click("#explode-isolate");
    assert.ok(await evaluate("[...occurrences.values()].every(o=>o.visible===o.path.startsWith('slide/upper/'))"));
    await screenshot("stage-y-build-isolated");
    results.exploded = {
        picked: hit,
        displayed,
        printed_pins_xz_mm: printedPinsXZ,
        measurement,
        dimension,
        isolated_part_extents_mm: extents,
        stage_keeper_offset_mm: stageOffset,
    };
    return source;
}

export async function explodedLive({ source, workspace, cli, live, navigate, evaluate, clickAt, worldPoint, until }) {
    const current = await live(source, "inspection_fixture");
    await navigate(current.url + "#explode=lift_disc&scope=upper&separation=65");
    await evaluate("setView('front')");
    const b = await evaluate("activePreset.balloons[0]");
    const placed = b.installed_mm.map((v, k) => v + (k === 2 ? 14.3 : 0));
    await clickAt(await worldPoint(placed));
    const picked = await until(
        "published installed point of displaced face",
        async () => (await (await fetch(current.url + "/selection")).json()).selection,
    );
    assert.equal(picked.occurrence, "upper/disc");
    assert.ok(Math.abs(picked.point_mm[2] - b.installed_mm[2]) < 0.1);
    const edit = join(workspace, "service-change.json");
    await writeFile(
        edit,
        JSON.stringify([{ op: "parameter.set", part: "fixture_base", name: "head_depth", value: 2.18 }]),
    );
    await cli(["apply", source, edit]);
    await until("live explosion restore", () =>
        evaluate(
            `data.revision!==${JSON.stringify(current.revision)} && activePreset?.drawing==='lift_disc' && separation===65 && occurrences.get('upper/disc').delta[2]===14.3`,
        ).catch(() => false),
    );
}
