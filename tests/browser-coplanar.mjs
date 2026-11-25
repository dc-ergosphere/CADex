import assert from "node:assert/strict";
import { writeFile } from "node:fs/promises";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

// Called by browser.mjs under offline network emulation for both renderers.
export async function coplanarProof({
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
}) {
    const project = join(workspace, "shelves.json"),
        html = join(workspace, "shelves.html");
    const fixture = {
        format: "cadex/1",
        units: "mm",
        parts: [
            {
                id: "shelf",
                features: [
                    { id: "base", op: "box", size: [20, 10, 4] },
                    { id: "rise", op: "box", size: [10, 10, 4], origin: [10, 0, 4] },
                    { id: "bore", op: "holes", centers: [[15, 6, 0]], diameter: 2 },
                    { id: "side_slot", op: "box", mode: "cut", size: [5, 2, 12], origin: [17, 2, -2] },
                ],
            },
        ],
        assemblies: [
            {
                id: "pair",
                instances: [
                    { id: "up", ref: "shelf" },
                    {
                        id: "inverted",
                        ref: "shelf",
                        rotation: { axis: [1, 0, 0], degrees: 180 },
                        translation: [20, 10, 8],
                    },
                ],
            },
        ],
    };
    await writeFile(project, JSON.stringify(fixture));
    await cli(["export", project, "pair", html]);
    // Compare in world mm; the browser uses normalized coordinates internally.
    async function capAreas() {
        return evaluate(`[...cut.sections].map(([owner,cap])=>{
            const t=cap.triangles,{u,v}=cut; let area=0;
            for(let i=0;i<t.length;i+=3){const [a,b,c]=[t[i],t[i+1],t[i+2]];
                area+=Math.abs((b[u]-a[u])*(c[v]-a[v])-(b[v]-a[v])*(c[u]-a[u]))*radius*radius/2;}
            return {occurrence:owner.path,area,closed:cap.closed};
        })`);
    }
    async function sample(bitmap, position) {
        const p = await worldPoint(position);
        const scale = bitmap.width / (await evaluate("innerWidth"));
        const offset = (Math.round(p.y * scale) * bitmap.width + Math.round(p.x * scale)) * bitmap.channels;
        return Array.from(bitmap.rgb.subarray(offset, offset + 3));
    }
    const results = {};
    for (const reverse of [false, true]) {
        const side = reverse ? "higher" : "lower";
        await navigate(pathToFileURL(html).href + "#section=z,4," + side);
        await select("#view", reverse ? "bottom" : "top");
        await mode("solid");
        await click("#fit");
        const image = await screenshot("coplanar-shelves-" + side);
        const area = await capAreas();
        assert.equal(area.length, 2);
        for (const part of area) {
            assert.ok(part.closed);
            assert.ok(Math.abs(part.area - (100 - 6 - Math.PI)) < 0.02, JSON.stringify(part));
        }
        const local = (x, y) => (reverse ? [20 + x, 10 - y, 4] : [x, y, 4]);
        const shelf = await sample(image, local(5, 6)),
            cap = await sample(image, local(12, 6));
        const bore = await sample(image, local(15, 6)),
            slot = await sample(image, local(19, 3));
        assert.ok(shelf[2] > shelf[0], "Original shelf should retain its surface color: " + shelf);
        assert.ok(cap[0] > 175 && cap[0] - cap[2] > 45, "Interior should have cap tint: " + cap);
        for (const rgb of [bore, slot]) assert.ok(rgb[0] < 100 && rgb[2] < 115, "Expected an open cut: " + rgb);
        await clickAt(await worldPoint(local(5, 6)));
        const hit = await evaluate("selected?.record");
        assert.equal(hit?.occurrence, reverse ? "inverted" : "up");
        assert.ok(Math.abs(hit.point_mm[2] - 4) < 1e-5, JSON.stringify(hit));
        const faces = await cli([
            "surface",
            project,
            "pair",
            ...hit.point_mm.map(String),
            "--occurrence",
            hit.occurrence,
        ]);
        const face = faces.matches.find((f) => f.face_index === hit.face_index);
        assert.equal(face?.geometry.surface.kind, "plane");
        assert.ok(face.distance_mm < 1e-6 && Math.abs(face.normal[2] - (reverse ? -1 : 1)) < 1e-6);
        await clickAt(await worldPoint(local(12, 6)));
        assert.equal(await evaluate("selected?.record ?? null"), null, "Selected hidden geometry through material");
        results[side] = { area, shelf, cap, bore, slot, picked: hit };
    }
    // Rebuild the issued engineering projects when their editable source is available.
    for (const [key, id, y] of [
        ["CADEX_SECTION_HOLDER", "union_holder", 8.5],
        ["CADEX_SECTION_CONVEYOR", "conveyor", -9],
    ]) {
        const path = process.env[key];
        if (!path) continue;
        const exportPath = join(workspace, id + "-section.html");
        await cli(["export", path, id, exportPath]);
        const native = await cli(["section", path, id, "--point", "0", String(y), "0", "--normal", "0", "1", "0"]);
        const references = new Map(
            native.occurrences.filter((o) => o.area_mm2 > 1e-5).map((o) => [o.occurrence, o.area_mm2]),
        );
        await navigate(pathToFileURL(exportPath).href + "#section=y," + y + ",higher");
        const areas = await capAreas();
        assert.equal(areas.length, references.size, id);
        for (const part of areas) {
            const expected = references.get(part.occurrence);
            assert.ok(
                part.closed && Math.abs(part.area - expected) < Math.max(0.03, expected * 0.003),
                JSON.stringify({ id, part, expected }),
            );
        }
        const image = await screenshot(id + "-section");
        let tinted = 0;
        for (let i = 0; i < image.rgb.length; i += image.channels) {
            const r = image.rgb[i],
                g = image.rgb[i + 1],
                b = image.rgb[i + 2];
            if (r > 175 && r - g > 18 && r - b > 45) tinted++;
        }
        assert.ok(tinted > 50, id + " has no visible section fill");
        results[id] = {
            occurrences: areas.length,
            mesh_area_mm2: areas.reduce((s, p) => s + p.area, 0),
            native_area_mm2: [...references.values()].reduce((s, a) => s + a, 0),
            tinted_pixels: tinted,
        };
    }
    return results;
}
