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
function mesh(owners = ["workpiece", "neighbor"]) {
    const vertices = [],
        indices = [],
        faces = [];
    function triangle(owner, a, b, c) {
        indices.push(...[a, b, c].map((p) => vertices.push(p) - 1));
        faces.push(owner);
    }
    function wall(owner, a, b, c, d) {
        triangle(owner, a, b, c);
        triangle(owner, d, c, a); // Intentional reversed winding on half the mesh.
    }
    return { triangle, wall, slice: (z) => buildViewerSection(vertices, indices, faces, owners, 2, z) };
}
function perimeter(cap) {
    return cap.segments.reduce((sum, [a, b]) => sum + Math.hypot(...a.map((v, i) => v - b[i])), 0);
}
function near(actual, expected, tolerance = 1e-7) {
    assert.ok(Math.abs(actual - expected) < tolerance, `${actual} vs ${expected}`);
}
for (const flip of [false, true]) {
    for (const scale of [1, 0.0001]) {
        const m = mesh(),
            cutZ = 4 * scale;
        const xz = [
            [0, 0],
            [20, 0],
            [20, 8],
            [10, 8],
            [10, 4],
            [0, 4],
        ];
        const p = (i, y) => [xz[i][0] * scale, y * scale, (flip ? 8 - xz[i][1] : xz[i][1]) * scale];
        for (const y of [0, 10]) {
            for (const [a, b, c] of [
                [0, 1, 4],
                [1, 2, 4],
                [2, 3, 4],
                [0, 4, 5],
            ])
                m.triangle(0, p(a, y), p(b, y), p(c, y));
        }
        for (let i = 0; i < 6; i++) {
            const j = (i + 1) % 6;
            // A T-junction on the riser does not change the actual cut.
            for (const [a, b] of i === 3
                ? [
                      [0, 3],
                      [3, 10],
                  ]
                : [[0, 10]])
                m.wall(0, p(i, a), p(j, a), p(j, b), p(i, b));
        }
        const cut = m.slice(cutZ + 1e-12),
            cap = cut.sections.get("workpiece");
        assert.equal(cap.closed, true);
        near(area(cap.triangles, 0, 1) / (scale * scale), 100, 1e-4);
        near(perimeter(cap) / scale, 40, 1e-4);
        assert.equal(viewerSectionContains(cut, "workpiece", [5 * scale, 5 * scale, cutZ]), false);
        assert.equal(viewerSectionContains(cut, "workpiece", [15 * scale, 5 * scale, cutZ]), true);
        assert.ok(cap.segments.flat().every((p) => p[0] >= 10 * scale - 1e-10));
    }
}
// Different footprints on either side of the plane. Their edge crossings are
// inside scanline slabs, and the narrow shoulder must remain visible from each side.
function prismWalls(m, owner, polygon, a, b) {
    for (let i = 0; i < polygon.length; i++) {
        const p = polygon[i],
            q = polygon[(i + 1) % polygon.length];
        m.wall(owner, [...p, a], [...q, a], [...q, b], [...p, b]);
    }
}
const stacked = mesh();
prismWalls(
    stacked,
    0,
    [
        [-1, -1],
        [1, -1],
        [1, 1],
        [-1, 1],
    ],
    -1,
    0,
);
prismWalls(
    stacked,
    0,
    [
        [0, -1.5],
        [1.5, 0],
        [0, 1.5],
        [-1.5, 0],
    ],
    0,
    1,
);
const shoulder = stacked.slice(0),
    polygon = shoulder.sections.get("workpiece");
near(area(polygon.triangles, 0, 1), 3.5);
near(perimeter(polygon), 4 + 2 * Math.SQRT2);
assert.equal(viewerSectionContains(shoulder, "workpiece", [0.9, 0.9, 0]), false);
assert.equal(viewerSectionContains(shoulder, "workpiece", [0, 1.2, 0]), false);
assert.equal(viewerSectionContains(shoulder, "workpiece", [0, 0, 0]), true);
const blind = mesh();
const square = (r) => [
    [-r, -r],
    [r, -r],
    [r, r],
    [-r, r],
];
prismWalls(blind, 0, square(3), -2, 2);
prismWalls(blind, 0, square(1), 0, 2);
prismWalls(
    blind,
    1,
    square(2).map(([x, y]) => [x + 5, y]),
    -2,
    2,
);
const floor = blind.slice(0);
near(area(floor.sections.get("workpiece").triangles, 0, 1), 32);
near(area(floor.sections.get("neighbor").triangles, 0, 1), 16);
assert.equal(viewerSectionContains(floor, "workpiece", [0, 0, 0]), false);
const paths = Array.from({ length: 1024 }, (_, i) => "cell/" + i);
const grid = mesh(paths);
for (let i = 0; i < paths.length; i++) {
    const footprint = square(0.01).map(([x, y]) => [x + (i % 32) * 0.02, y + Math.floor(i / 32) * 0.02]);
    prismWalls(grid, i, footprint, -0.01, 0.01);
}
const cells = grid.slice(0);
assert.equal(cells.sections.size, 1024);
for (const path of paths) near(area(cells.sections.get(path).triangles, 0, 1), 0.0004, 1e-12);
console.log("Section caps preserve shelves, hole floors, touching occurrences and one-sided trace intersections.");
