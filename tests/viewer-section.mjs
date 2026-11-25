import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { runInNewContext } from "node:vm";

const source = await readFile(new URL("../src/viewer-section.js", import.meta.url), "utf8");
const { buildViewerSection, viewerSectionContains, clipViewerSectionLine } = runInNewContext(
    source + "\n;({buildViewerSection,viewerSectionContains,clipViewerSectionLine})",
);
const vertices = [],
    indices = [],
    faceIndices = [];
const owners = [{ path: "left" }, { path: "right" }];
// Two square hollow sections, each 4 x 4 x 2 with a 2 x 2 central opening.
for (const [id, shift] of [0, 4].entries()) {
    function ring(r, z) {
        return [
            [-r, -r],
            [r, -r],
            [r, r],
            [-r, r],
        ].map(([x, y]) => vertices.push([x + shift, y, z]) - 1);
    }
    function quad(a, b, c, d) {
        indices.push(a, b, c, c, d, a);
        faceIndices.push(id, id);
    }
    const outer = [ring(2, -1), ring(2, 1)],
        inner = [ring(1, -1), ring(1, 1)];
    for (let i = 0; i < 4; i++) {
        const j = (i + 1) % 4;
        quad(outer[0][i], outer[0][j], outer[1][j], outer[1][i]);
        quad(inner[0][j], inner[0][i], inner[1][i], inner[1][j]);
        for (const k of [0, 1]) quad(outer[k][i], inner[k][i], inner[k][j], outer[k][j]);
    }
}
function area(tris, u, v) {
    let area = 0;
    for (let i = 0; i < tris.length; i += 3) {
        const [a, b, c] = tris.slice(i, i + 3);
        area += Math.abs((b[u] - a[u]) * (c[v] - a[v]) - (b[v] - a[v]) * (c[u] - a[u])) / 2;
    }
    return area;
}
const section = (axis, at) => buildViewerSection(vertices, indices, faceIndices, owners, axis, at);
for (const z of [-0.73, 0, 0.75]) {
    const cut = section(2, z);
    assert.equal(cut.sections.size, 2);
    for (const [i, owner] of owners.entries()) {
        const cap = cut.sections.get(owner);
        assert.equal(cap.closed, true);
        assert.ok(Math.abs(area(cap.triangles, cut.u, cut.v) - 12) < 1e-10);
        assert.equal(viewerSectionContains(cut, owner, [4 * i, 0, z]), false);
        assert.equal(viewerSectionContains(cut, owner, [4 * i + 1.5, 0, z]), true);
    }
}
const longitudinal = section(0, 0);
assert.ok(Math.abs(area(longitudinal.sections.get(owners[0]).triangles, 1, 2) - 4) < 1e-10);
assert.equal(longitudinal.sections.has(owners[1]), false);
for (const z of [-1, 1, 1.5]) assert.equal(section(2, z).sections.size, 0);
assert.equal(section(0, 2).sections.size, 0, "touching planar faces have no interior cut");
for (const sign of [-1, 1]) {
    const line = clipViewerSectionLine([-1, 0, 0], [1, 0, 0], 0, 0, sign);
    assert.deepEqual(
        Array.from(line, (p) => p[0]),
        sign === 1 ? [-1, 0] : [0, 1],
    );
}
console.log("Section caps preserve holes, independent occurrences and plane-side visibility.");
