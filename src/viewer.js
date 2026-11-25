/* Camera interaction, axis gizmo and shading adapted from atk-mesh / mesh-workbench.
MIT License

Copyright (c) 2026 Nathan Chambers

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
*/
"use strict";
const el = (id) => document.getElementById(id);
let canvas = el("viewport");
const palette = [
    [168, 186, 194],
    [118, 166, 166],
    [198, 171, 132],
    [142, 163, 190],
    [175, 151, 172],
    [158, 177, 148],
];
const amber = [244, 180, 91];
const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const sub = (a, b) => a.map((x, k) => x - b[k]);
const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const unit = (a) => {
    const length = Math.hypot(...a) || 1;
    return a.map((n) => n / length);
};
const clamp = (x, lo, hi) => Math.min(hi, Math.max(lo, x));
const size = [0, 1, 2].map((i) => data.bounds[i + 3] - data.bounds[i]);
const center = size.map((s, i) => data.bounds[i] + s / 2);
const radius = Math.hypot(...size) / 2 || 1;
const local = (p) => p.map((v, i) => (v - center[i]) / radius);
const vertices = data.vertices.map(local);
const installedVertices = vertices.slice();
let displayBounds = data.bounds,
    displayRadius = 1;
const occurrences = new Map(),
    materials = new Map();
function newBounds() {
    return [Infinity, Infinity, Infinity, -Infinity, -Infinity, -Infinity];
}
function addToBounds(b, p) {
    for (let k = 0; k < 3; k++) {
        b[k] = Math.min(b[k], p[k]);
        b[k + 3] = Math.max(b[k + 3], p[k]);
    }
}
const faceOwners = data.faces.map((face) => {
    const style = data.regionStyles?.[face.part];
    if (!materials.has(face.part)) materials.set(face.part, style?.color ?? palette[materials.size % palette.length]);
    if (!occurrences.has(face.occurrence))
        occurrences.set(face.occurrence, {
            path: face.occurrence,
            part: face.part,
            color: materials.get(face.part),
            bounds: newBounds(),
            ranges: [],
            curves: [],
            visible: style?.visible ?? true,
        });
    return occurrences.get(face.occurrence);
});
for (let i = 0; i < data.indices.length; i += 3) {
    const owner = faceOwners[data.faceIndices[i / 3]],
        ranges = owner.ranges;
    if (!ranges.length || ranges[ranges.length - 1].end !== i) ranges.push({ start: i, end: i });
    ranges[ranges.length - 1].end = i + 3;
    for (let j = i; j < i + 3; j++) addToBounds(owner.bounds, vertices[data.indices[j]]);
}
for (const edge of data.edges || []) {
    const group = occurrences.get(edge.occurrence);
    if (group && edge.points.length > 1) group.curves.push(edge.points.map(local));
}
for (const o of occurrences.values()) {
    o.installedBounds = o.bounds;
    o.installedCurves = o.curves;
    o.delta = [0, 0, 0];
}
const isoPitch = Math.asin(1 / Math.sqrt(3)),
    halfPi = Math.PI / 2;
const views = {
    iso: [Math.PI / 4, isoPitch],
    front: [0, 0],
    back: [Math.PI, 0],
    right: [halfPi, 0],
    left: [-halfPi, 0],
    top: [0, halfPi],
    bottom: [0, -halfPi],
};
let yaw = views.iso[0],
    pitch = isoPitch,
    target = [0, 0, 0],
    halfSpan = 1,
    fitExtents = [1, 1, 0],
    fitWithDimensions = false,
    framed = true,
    zoom = 1,
    mode = "edges",
    perspective = false,
    selected = null;
let frame = 0,
    renderer,
    liveProblem = "",
    graphicsProblem = "";
let cut = null;
function cutSign() {
    return el("section-reverse").checked ? -1 : 1;
}
function cutSide(p) {
    return cut ? cutSign() * (p[cut.axis] - cut.at) : -1;
}
function capColor(o) {
    return o.color.map((channel, k) => Math.round(0.42 * channel + 0.58 * [225, 155, 94][k]));
}
function updateCutSummary() {
    if (!cut) {
        el("section-summary").textContent = "";
        return;
    }
    const visible = [...cut.sections].filter(([owner]) => owner.visible);
    const open = visible.filter(([, body]) => !body.closed).length;
    el("section-summary").textContent =
        visible.length +
        " intersected occurrence" +
        (visible.length === 1 ? "" : "s") +
        (open ? " · " + open + " open mesh contour" + (open === 1 ? "" : "s") : "");
}
function setCut(axis, mmValue) {
    const enabled = Number.isInteger(axis) && axis >= 0 && axis < 3;
    el("section-axis").value = enabled ? String(axis) : "off";
    el("section-settings").hidden = !enabled;
    el("section-open").setAttribute("aria-pressed", String(enabled));
    if (!enabled) cut = null;
    else {
        const lo = displayBounds[axis],
            hi = displayBounds[axis + 3];
        const value = clamp(Number.isFinite(mmValue) ? mmValue : (lo + hi) / 2, lo, hi);
        const at = (value - center[axis]) / radius;
        if (!cut || cut.axis !== axis || cut.at !== at) {
            cut = buildViewerSection(vertices, data.indices, data.faceIndices, faceOwners, axis, at);
        }
        const number = el("section-position");
        number.min = String(lo);
        number.max = String(hi);
        number.value = String(Number(value.toFixed(7)));
        el("section-slide").value = String(hi > lo ? ((value - lo) / (hi - lo)) * 1000 : 0);
    }
    if (selected && cutSide(local(displayPoint(selected.point, selected.record.occurrence))) > 1e-10) select(null);
    if (firstPick && cutSide(local(displayPoint(firstPick.point, firstPick.path))) > 1e-10) {
        firstPick = null;
        updateMeasureControls();
    }
    updateCutSummary();
    schedule();
}
function setPanelVisibility(name, open) {
    for (const panel of ["objects", "dimensions", "section", "explode", "motion"]) {
        if (panel !== name && !open) continue;
        const shown = panel === name && open;
        el(panel + "-panel").hidden = !shown;
        el(panel + "-open").setAttribute("aria-expanded", String(shown));
    }
}
function sectionPanel(open) {
    setPanelVisibility("section", open);
    el(open ? "section-axis" : "section-open").focus();
}
function applySectionLink() {
    const preset = new URLSearchParams(location.hash.slice(1)).get("section");
    if (!preset) return;
    const [axisName, raw, side = "lower", ...extra] = preset.split(",");
    const axis = ["x", "y", "z"].indexOf(axisName.toLowerCase());
    const mm = Number(raw);
    if (axis < 0 || !raw?.trim() || !Number.isFinite(mm) || !["lower", "higher"].includes(side) || extra.length) return;
    el("section-reverse").checked = side === "higher";
    setCut(axis, mm);
}
window.addEventListener("hashchange", (event) => {
    if (motionActive) resetMotion();
    const previous = new URLSearchParams(new URL(event.oldURL).hash.slice(1));
    applyExplodeLink(previous);
    if (previous.has("section") && !new URLSearchParams(location.hash.slice(1)).has("section")) setCut(NaN);
    else applySectionLink();
    applyReviewVisibility(previous);
    applyDimensionLink(previous);
    applyDetailCamera(previous);
});

// Open an installed pair and a physical region of interest straight from a
// review link. Model coordinates keep close-ups meaningful on different screens.
function applyReviewVisibility(previous) {
    const params = new URLSearchParams(location.hash.slice(1));
    const paths = params.getAll("show");
    if (!paths.length && !previous?.has("show")) return;
    if (paths.some(path => !occurrences.has(path))) return;
    const chosen = new Set(paths);
    for (const o of occurrences.values())
        o.visible = paths.length ? chosen.has(o.path) : (data.regionStyles?.[o.part]?.visible ?? true);
    syncVisibility();
    fit();
}
function applyDetailCamera(previous) {
    const params = new URLSearchParams(location.hash.slice(1));
    if (!params.has("drawing") && (params.has("overall") || previous?.has("overall"))) {
        el("dimension-overall").checked = params.get("overall") !== "0";
        fit();
    }
    const raw = params.get("detail");
    if (!raw) {
        if (previous?.has("detail")) fit();
        return;
    }
    const fields = raw.split(",");
    const [x,y,z,halfHeight,yawDeg,pitchDeg] = fields.map(Number);
    if (fields.length !== 6 || fields.some(v => !v.trim() || !Number.isFinite(Number(v))) ||
        halfHeight < 1e-7 || Math.abs(pitchDeg) > 90) return;
    const nextTarget = local([x,y,z]);
    const span = halfHeight / radius;
    if (!nextTarget.every(Number.isFinite) || !Number.isFinite(span)) return;
    target = nextTarget;
    yaw = (yawDeg % 360) * Math.PI/180;
    pitch = pitchDeg * Math.PI/180;
    perspective = params.get("projection") === "perspective";
    el("projection").value = perspective ? "perspective" : "orthographic";
    el("view").value = Object.keys(views).find(v => Math.abs(views[v][0]-yaw)<1e-8 &&
        Math.abs(views[v][1]-pitch)<1e-8) ?? "custom";
    framed = false;
    fitWithDimensions = false;
    fitExtents = [0,span/1.25,0];
    zoom = 1;
    resize();
}
function notice() {
    const n = el("notice");
    n.textContent = graphicsProblem || liveProblem;
    n.hidden = !n.textContent;
}
function basis() {
    const c = Math.cos(yaw),
        s = Math.sin(yaw),
        u = Math.sin(pitch),
        v = Math.cos(pitch);
    return { right: [c, s, 0], up: [-s * u, c * u, v], forward: [s * v, -c * v, u] };
}
function camera() {
    const b = basis(),
        halfY = halfSpan / zoom;
    const halfX = (halfY * canvas.width) / canvas.height;
    const centerDepth = -dot(target, b.forward);
    // Keep the near plane ahead of the model even when zooming into a detail.
    const distance = Math.max(halfSpan * 2.65, centerDepth + 1.25 * displayRadius);
    const near = Math.max(0.01, distance - centerDepth - 1.04 * displayRadius),
        far = distance - centerDepth + 1.04 * displayRadius;
    return { ...b, target, halfX, halfY, distance, near, far, perspective };
}
function project(p, c) {
    const q = sub(p, c.target),
        z = c.distance - dot(q, c.forward);
    const scale = c.perspective ? c.distance / z : 1;
    return [
        ((1 + (dot(q, c.right) * scale) / c.halfX) * canvas.width) / 2,
        ((1 - (dot(q, c.up) * scale) / c.halfY) * canvas.height) / 2,
        z,
    ];
}
function fit() {
    const visible = Array.from(occurrences.values()).filter((o) => o.visible);
    const bbox = newBounds();
    for (const o of visible) {
        addToBounds(bbox, o.bounds.slice(0, 3));
        addToBounds(bbox, o.bounds.slice(3));
    }
    if (!visible.length) return;
    const witnesses = [];
    if (!motionActive && el("dimension-overall").checked && dimensionBounds) {
        for (let mask = 0; mask < 8; mask++) {
            witnesses.push(local([0, 1, 2].map((k) => dimensionBounds[k + (mask & (1 << k) ? 3 : 0)])));
        }
    }
    for (const row of motionActive ? [] : visibleDrawingRows) {
        witnesses.push(local(row.labelPoint));
        for (const line of row.lines) for (const point of line) witnesses.push(local(point));
    }
    for (const row of motionActive ? [] : measurements.filter(ownersVisible).map(displayMeasurement))
        witnesses.push(local(row.start), local(row.end));
    for (const point of witnesses) addToBounds(bbox, point);
    target = [0, 1, 2].map((k) => (bbox[k] + bbox[k + 3]) / 2);
    const b = basis();
    fitExtents = [0, 0, 0];
    fitWithDimensions = witnesses.length > 0;
    framed = true;
    function extend(point) {
        const q = sub(point, target);
        fitExtents[0] = Math.max(fitExtents[0], Math.abs(dot(q, b.right)));
        fitExtents[1] = Math.max(fitExtents[1], Math.abs(dot(q, b.up)));
        if (perspective) fitExtents[2] = Math.max(fitExtents[2], dot(q, b.forward) / 2.65);
    }
    // Save the visible projected extents so rotating a phone can preserve its framing.
    for (const o of visible)
        for (const r of o.ranges) for (let i = r.start; i < r.end; i++) extend(vertices[data.indices[i]]);
    for (const point of witnesses) extend(point);
    zoom = 1;
    resize();
}
function resize() {
    const width = Math.max(canvas.clientWidth, 1);
    const height = Math.max(canvas.clientHeight, 1);
    // Dimension text and witnesses have a fixed paper-like screen size at every zoom.
    const padX = fitWithDimensions ? Math.min(64, width * 0.22) : 0;
    const padY = fitWithDimensions ? Math.min(68, height * 0.2) : 0;
    const horizontal = ((fitExtents[0] * height) / width + fitExtents[2]) * Math.max(1.25, width / (width - 2 * padX));
    const vertical = (fitExtents[1] + fitExtents[2]) * Math.max(1.25, height / (height - 2 * padY));
    halfSpan = Math.max(1e-7, horizontal, vertical);
    schedule();
}
function schedule() {
    if (!frame) frame = requestAnimationFrame(draw);
}
function draw() {
    frame = 0;
    if (!renderer) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const w = Math.max(1, Math.round(canvas.clientWidth * dpr)),
        h = Math.max(1, Math.round(canvas.clientHeight * dpr));
    if (canvas.width !== w || canvas.height !== h) {
        canvas.width = w;
        canvas.height = h;
    }
    const c = camera();
    renderer.draw(c);
    if (!motionActive && typeof drawDimensionOverlay === "function") {
        drawDimensionOverlay({
            svg: el("dimension-overlay"),
            canvas,
            projectWorld: (point) => project(local(point), c),
            bounds: el("dimension-overall").checked ? dimensionBounds : null,
            authored: visibleDrawingRows,
            measured: measurements.filter(ownersVisible).map(displayMeasurement),
            pendingPoint: firstPick ? displayPoint(firstPick.point, firstPick.path) : null,
        });
    }
    updateGizmo();
    drawExplodedBalloons(c);
    canvas.dataset.ready = "true";
}
function setView(view) {
    if (!views[view]) return;
    [yaw, pitch] = views[view];
    el("view").value = view;
    if (framed) fit();
    else schedule();
}

function webglRenderer(gl) {
    const vertex = `#version 300 es
    layout(location=0) in vec3 position;
    layout(location=1) in vec3 normal;
    layout(location=2) in float faceId;
    uniform mat3 view;
    uniform vec3 target;
    uniform vec2 halfSize;
    uniform vec3 clipRange;
    uniform bool perspective;
    uniform vec3 occurrenceOffset;
    uniform mat3 occurrenceRotation;
    uniform bool line;
    out vec3 viewNormal;
    out vec3 modelPosition;
    flat out int face;
    void main(){
        vec3 posed=occurrenceRotation*position+occurrenceOffset;
        vec3 q=view*(posed-target);
        float d=clipRange.x, z=d-q.z, n=clipRange.y, f=clipRange.z;
        if(perspective){
            gl_Position=vec4(q.xy*d/halfSize,((f+n)*z-2.0*f*n)/(f-n),z);
        }else{
            gl_Position=vec4(q.xy/halfSize,(2.0*z-f-n)/(f-n),1.0);
        }
        if(line) gl_Position.z-=0.0005*gl_Position.w;
        viewNormal=view*occurrenceRotation*normal;
        modelPosition=posed;
        face=int(faceId+0.5);
    }`;
    const fragment = `#version 300 es
    precision highp float;
    precision highp int;
    flat in int face;
    in vec3 viewNormal;
    in vec3 modelPosition;
    uniform vec4 sectionPlane;
    uniform bool cap;
    uniform vec3 color;
    uniform int selectedFace;
    uniform bool line;
    uniform bool selectedOnly;
    out vec4 pixel;
    void main(){
        if(dot(sectionPlane.xyz,modelPosition)>sectionPlane.w+0.0000001) discard;
        if(line || cap){pixel=vec4(color,1.0);return;}
        if(selectedOnly && face!=selectedFace) discard;
        vec3 n=normalize(viewNormal);
        float key=max(0.0,dot(n,normalize(vec3(-.45,.72,.72))));
        float fill=max(0.0,dot(n,normalize(vec3(.8,.25,.35))));
        float shade=.42+.53*key+.24*fill;
        vec3 base=face==selectedFace?vec3(244.,180.,91.)/255.:color;
        pixel=vec4(base*shade,1.0);
    }`;
    function compile(kind, text) {
        const shader = gl.createShader(kind);
        gl.shaderSource(shader, text);
        gl.compileShader(shader);
        if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) throw Error(gl.getShaderInfoLog(shader));
        return shader;
    }
    const program = gl.createProgram();
    const shaders = [compile(gl.VERTEX_SHADER, vertex), compile(gl.FRAGMENT_SHADER, fragment)];
    for (const shader of shaders) gl.attachShader(program, shader);
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw Error(gl.getProgramInfoLog(program));
    for (const shader of shaders) gl.deleteShader(shader);
    gl.useProgram(program);
    const u = {};
    for (const name of [
        "view",
        "target",
        "halfSize",
        "clipRange",
        "perspective",
        "line",
        "color",
        "selectedFace",
        "selectedOnly",
        "occurrenceOffset",
        "occurrenceRotation",
        "sectionPlane",
        "cap",
    ])
        u[name] = gl.getUniformLocation(program, name);
    function place(o) {
        const m=o?.motionLocal ?? motionIdentity;
        gl.uniformMatrix3fv(u.occurrenceRotation,false,[m[0],m[4],m[8],m[1],m[5],m[9],m[2],m[6],m[10]]);
        gl.uniform3fv(u.occurrenceOffset,o?.motionLocal ? [m[3],m[7],m[11]] : o ? o.delta.map(v=>v/radius) : [0,0,0]);
    }
    function upload(values, stride, attributes) {
        const vao = gl.createVertexArray();
        gl.bindVertexArray(vao);
        const buffer = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
        gl.bufferData(gl.ARRAY_BUFFER, values, gl.STATIC_DRAW);
        let offset = 0;
        attributes.forEach((length, index) => {
            gl.enableVertexAttribArray(index);
            gl.vertexAttribPointer(index, length, gl.FLOAT, false, stride * 4, offset * 4);
            offset += length;
        });
        return { vao, buffer };
    }
    const surfaces = new Float32Array(data.indices.length * 7);
    for (let i = 0; i < data.indices.length; i += 3) {
        const a = installedVertices[data.indices[i]],
            b = installedVertices[data.indices[i + 1]],
            c = installedVertices[data.indices[i + 2]];
        const flat = data.normals ? null : unit(cross(sub(b, a), sub(c, a)));
        for (let k = i; k < i + 3; k++) {
            const id = data.indices[k];
            surfaces.set(installedVertices[id], 7 * k);
            surfaces.set(data.normals?.[id] || flat, 7 * k + 3);
            surfaces[7 * k + 6] = data.faceIndices[i / 3];
        }
    }
    const tris = upload(surfaces, 7, [3, 3, 1]);
    const lines = [];
    for (const o of occurrences.values()) {
        o.lineStart = lines.length / 3;
        for (const path of o.installedCurves)
            for (let i = 1; i < path.length; i++) lines.push(...path[i - 1], ...path[i]);
        o.lineCount = lines.length / 3 - o.lineStart;
    }
    const edges = upload(new Float32Array(lines), 3, [3]);
    const cutBuffer = upload(new Float32Array(), 3, [3]);
    let currentCut,
        cutRanges = [];
    function uploadCut() {
        if (currentCut === cut) return;
        currentCut = cut;
        const points = [];
        cutRanges = [];
        if (cut)
            for (const [owner, part] of cut.sections) {
                const start = points.length / 3;
                for (const p of part.triangles) points.push(...p);
                const lines = points.length / 3;
                for (const [a, b] of part.segments) points.push(...a, ...b);
                cutRanges.push({ owner, start, count: lines - start, lines, lineCount: points.length / 3 - lines });
            }
        gl.bindBuffer(gl.ARRAY_BUFFER, cutBuffer.buffer);
        gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(points), gl.DYNAMIC_DRAW);
    }
    gl.clearColor(0, 0, 0, 0);
    gl.depthFunc(gl.LEQUAL);
    return {
        draw(c) {
            if (gl.isContextLost()) return;
            gl.viewport(0, 0, canvas.width, canvas.height);
            gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
            gl.useProgram(program);
            const r = c.right,
                v = c.up,
                w = c.forward;
            gl.uniformMatrix3fv(
                u.view,
                false,
                new Float32Array([r[0], v[0], w[0], r[1], v[1], w[1], r[2], v[2], w[2]]),
            );
            gl.uniform3fv(u.target, c.target);
            gl.uniform2f(u.halfSize, c.halfX, c.halfY);
            gl.uniform3f(u.clipRange, c.distance, c.near, c.far);
            gl.uniform1i(u.perspective, c.perspective);
            gl.uniform1i(u.selectedFace, selected?.face ?? -1);
            uploadCut();
            const plane = [0, 0, 0, 0];
            if (cut) {
                plane[cut.axis] = cutSign();
                plane[3] = cutSign() * cut.at;
            }
            gl.uniform4fv(u.sectionPlane, plane);
            gl.uniform1i(u.cap, false);
            gl.enable(gl.DEPTH_TEST);
            gl.uniform1i(u.line, false);
            gl.uniform1i(u.selectedOnly, mode === "wireframe");
            gl.bindVertexArray(tris.vao);
            for (const o of occurrences.values()) {
                if (!o.visible || (mode === "wireframe" && o.path !== selected?.record.occurrence)) continue;
                place(o);
                gl.uniform3fv(
                    u.color,
                    presentationColor(o).map((n) => n / 255),
                );
                for (const range of o.ranges) gl.drawArrays(gl.TRIANGLES, range.start, range.end - range.start);
            }
            if (cut && mode !== "wireframe") {
                place(null);
                gl.uniform1i(u.cap, true);
                gl.bindVertexArray(cutBuffer.vao);
                for (const r of cutRanges)
                    if (r.owner.visible) {
                        gl.uniform3fv(
                            u.color,
                            capColor(r.owner).map((n) => n / 255),
                        );
                        gl.drawArrays(gl.TRIANGLES, r.start, r.count);
                    }
                gl.uniform1i(u.cap, false);
            }
            if (mode !== "solid") {
                gl.bindVertexArray(edges.vao);
                gl.uniform1i(u.line, true);
                if (mode === "wireframe") gl.disable(gl.DEPTH_TEST);
                for (const o of occurrences.values()) {
                    if (!o.visible) continue;
                    place(o);
                    gl.uniform3fv(
                        u.color,
                        mode === "wireframe" ? presentationColor(o).map((n) => n / 255) : [0.12, 0.16, 0.18],
                    );
                    gl.drawArrays(gl.LINES, o.lineStart, o.lineCount);
                }
                if (cut) {
                    place(null);
                    gl.bindVertexArray(cutBuffer.vao);
                    gl.uniform3fv(u.color, mode === "wireframe" ? [0.98, 0.71, 0.4] : [0.29, 0.19, 0.1]);
                    for (const r of cutRanges) if (r.owner.visible) gl.drawArrays(gl.LINES, r.lines, r.lineCount);
                }
            }
        },
    };
}

function softwareRenderer() {
    const ctx = canvas.getContext("2d");
    let pixels, depth;
    const key = unit([-0.45, 0.72, 0.72]),
        fill = unit([0.8, 0.25, 0.35]);
    function segment(a, b, c, color, wire) {
        const dx = b[0] - a[0],
            dy = b[1] - a[1];
        let first = 0,
            last = 1;
        for (let k = 0; k < 2; k++) {
            const delta = k ? dy : dx,
                end = k ? canvas.height - 1 : canvas.width - 1;
            if (Math.abs(delta) < 1e-12) {
                if (a[k] < 0 || a[k] > end) return;
                continue;
            }
            const p = -a[k] / delta,
                q = (end - a[k]) / delta;
            first = Math.max(first, Math.min(p, q));
            last = Math.min(last, Math.max(p, q));
        }
        if (last < first) return;
        const count = Math.max(1, Math.ceil(Math.max(Math.abs(dx), Math.abs(dy)) * (last - first)));
        for (let i = 0; i <= count; i++) {
            const t = first + ((last - first) * i) / count;
            const x = Math.round(a[0] + t * dx),
                y = Math.round(a[1] + t * dy);
            const index = y * canvas.width + x;
            const z = c.perspective ? 1 / ((1 - t) / a[2] + t / b[2]) : a[2] + (b[2] - a[2]) * t;
            if (!wire && z > depth[index] + 0.002) continue;
            pixels.data.set(color, index * 4);
        }
    }
    function raster(a, b, d, c, rgb, sides) {
        const bx = b[0] - a[0],
            by = b[1] - a[1],
            dx = d[0] - a[0],
            dy = d[1] - a[1];
        const area = bx * dy - by * dx;
        if (Math.abs(area) < 1e-12) return;
        const left = Math.max(0, Math.floor(Math.min(a[0], b[0], d[0])));
        const right = Math.min(canvas.width - 1, Math.ceil(Math.max(a[0], b[0], d[0])));
        const top = Math.max(0, Math.floor(Math.min(a[1], b[1], d[1])));
        const bottom = Math.min(canvas.height - 1, Math.ceil(Math.max(a[1], b[1], d[1])));
        // Barycentric signs in perspective are weighted by inverse screen depth.
        if (sides && c.perspective) sides = [sides[0] / a[2], sides[1] / b[2], sides[2] / d[2]];
        for (let y = top; y <= bottom; y++)
            for (let x = left; x <= right; x++) {
                const px = x + 0.5 - a[0],
                    py = y + 0.5 - a[1];
                const u = (px * dy - py * dx) / area,
                    v = (bx * py - by * px) / area,
                    t = 1 - u - v;
                if (u < 0 || v < 0 || t < 0) continue;
                if (sides && t * sides[0] + u * sides[1] + v * sides[2] > 1e-10) continue;
                const z = c.perspective ? 1 / (t / a[2] + u / b[2] + v / d[2]) : t * a[2] + u * b[2] + v * d[2];
                const index = y * canvas.width + x;
                if (z >= depth[index]) continue;
                depth[index] = z;
                const offset = index * 4;
                pixels.data[offset] = rgb[0];
                pixels.data[offset + 1] = rgb[1];
                pixels.data[offset + 2] = rgb[2];
                pixels.data[offset + 3] = 255;
            }
    }
    return {
        draw(c) {
            const w = canvas.width,
                h = canvas.height;
            if (!pixels || w !== pixels.width || h !== pixels.height) {
                pixels = ctx.createImageData(w, h);
                depth = new Float32Array(w * h);
            }
            pixels.data.fill(0);
            depth.fill(Infinity);
            const screen = vertices.map((p) => project(p, c));
            const distances = cut ? vertices.map((p) => cutSign() * (p[cut.axis] - cut.at)) : null;
            for (let i = 0; i < data.indices.length; i += 3) {
                const f = data.faceIndices[i / 3],
                    o = faceOwners[f];
                if (!o.visible || (mode === "wireframe" && selected?.face !== f)) continue;
                const ia = data.indices[i],
                    ib = data.indices[i + 1],
                    ic = data.indices[i + 2];
                const a = screen[ia],
                    b = screen[ib],
                    d = screen[ic];
                const sides = distances ? [distances[ia], distances[ib], distances[ic]] : null;
                if (sides && Math.min(...sides) > 1e-10) continue;
                const normals = data.normals;
                const n = normals
                    ? unit(normals[ia].map((v, k) => v + normals[ib][k] + normals[ic][k]))
                    : unit(cross(sub(vertices[ib], vertices[ia]), sub(vertices[ic], vertices[ia])));
                const posedNormal = normals && o.motion ? motionPoint(o.motion,n,false) : n;
                const viewN = [dot(posedNormal, c.right), dot(posedNormal, c.up), dot(posedNormal, c.forward)];
                const light = 0.42 + 0.53 * Math.max(0, dot(key, viewN)) + 0.24 * Math.max(0, dot(fill, viewN));
                const rgb = (f === selected?.face ? amber : presentationColor(o)).map((n) => n * light);
                raster(a, b, d, c, rgb, sides && Math.max(...sides) > 0 ? sides : null);
            }
            if (cut && mode !== "wireframe")
                for (const [owner, part] of cut.sections) {
                    if (!owner.visible) continue;
                    const rgb = capColor(owner),
                        tris = part.triangles;
                    for (let i = 0; i < tris.length; i += 3)
                        raster(project(tris[i], c), project(tris[i + 1], c), project(tris[i + 2], c), c, rgb, null);
                }
            if (mode !== "solid")
                for (const o of occurrences.values()) {
                    if (!o.visible) continue;
                    const color = mode === "wireframe" ? [...presentationColor(o), 255] : [31, 41, 46, 255];
                    for (const path of o.curves) {
                        let a = project(path[0], c);
                        for (let i = 1; i < path.length; i++) {
                            const b = project(path[i], c);
                            if (cut) {
                                const line = clipViewerSectionLine(path[i - 1], path[i], cut.axis, cut.at, cutSign());
                                if (line)
                                    segment(project(line[0], c), project(line[1], c), c, color, mode === "wireframe");
                            } else segment(a, b, c, color, mode === "wireframe");
                            a = b;
                        }
                    }
                    if (cut)
                        for (const [p, q] of cut.sections.get(o)?.segments ?? []) {
                            const color = mode === "wireframe" ? [250, 181, 102, 255] : [74, 48, 25, 255];
                            segment(project(p, c), project(q, c), c, color, mode === "wireframe");
                        }
                }
            ctx.putImageData(pixels, 0, 0);
        },
    };
}
function initRenderer() {
    const gl = canvas.getContext("webgl2", { antialias: true, alpha: true });
    if (gl) {
        try {
            renderer = webglRenderer(gl);
            canvas.dataset.renderer = "webgl2";
            canvas.addEventListener("webglcontextlost", (event) => {
                event.preventDefault();
                canvas.dataset.ready = "false";
                graphicsProblem = "Graphics paused. Waiting for the browser to restore the viewport.";
                notice();
            });
            canvas.addEventListener("webglcontextrestored", () => {
                renderer = webglRenderer(gl);
                graphicsProblem = "";
                notice();
                schedule();
            });
            return;
        } catch (error) {
            console.warn("CADex WebGL renderer", error);
            const replacement = canvas.cloneNode(false);
            canvas.replaceWith(replacement);
            canvas = replacement;
        }
    }
    renderer = softwareRenderer();
    canvas.dataset.renderer = "canvas2d";
}
function capDepthAt(x, y, c) {
    if (!cut || mode === "wireframe") return Infinity;
    const sx = ((2 * x) / canvas.width - 1) * c.halfX,
        sy = (1 - (2 * y) / canvas.height) * c.halfY;
    const inPlane = c.target.map((n, k) => n + sx * c.right[k] + sy * c.up[k]);
    const origin = c.forward.map((v, k) => c.distance * v + (c.perspective ? c.target[k] : inPlane[k]));
    const direction = sub(inPlane, origin);
    if (Math.abs(direction[cut.axis]) < 1e-12) return Infinity;
    const t = (cut.at - origin[cut.axis]) / direction[cut.axis];
    if (t <= 0) return Infinity;
    const p = origin.map((v, k) => v + t * direction[k]);
    for (const owner of cut.sections.keys()) {
        if (owner.visible && viewerSectionContains(cut, owner, p)) return project(p, c)[2] + 1e-8;
    }
    return Infinity;
}
function hitAt(x, y, c, projected) {
    let nearest = capDepthAt(x, y, c),
        hit = null;
    for (let i = 0; i < data.indices.length; i += 3) {
        const face = data.faceIndices[i / 3];
        if (!faceOwners[face].visible) continue;
        const ia = data.indices[i],
            ib = data.indices[i + 1],
            ic = data.indices[i + 2];
        const a = projected[ia],
            b = projected[ib],
            d = projected[ic];
        const bx = b[0] - a[0],
            by = b[1] - a[1],
            dx = d[0] - a[0],
            dy = d[1] - a[1];
        const area = bx * dy - by * dx;
        if (Math.abs(area) < 1e-12) continue;
        const px = x - a[0],
            py = y - a[1],
            u = (px * dy - py * dx) / area,
            v = (bx * py - by * px) / area;
        if (u < -1e-8 || v < -1e-8 || u + v > 1 + 1e-8) continue;
        let wa = 1 - u - v,
            wb = u,
            wc = v;
        if (c.perspective) {
            wa /= a[2];
            wb /= b[2];
            wc /= d[2];
            const total = wa + wb + wc;
            wa /= total;
            wb /= total;
            wc /= total;
        }
        const z = wa * a[2] + wb * b[2] + wc * d[2];
        if (z >= nearest) continue;
        const point = data.vertices[ia].map((n, k) => wa * n + wb * data.vertices[ib][k] + wc * data.vertices[ic][k]);
        if (cut && cutSide(local(displayPoint(point, faceOwners[face].path))) > 1e-8) continue;
        nearest = z;
        const { occurrence, part, face_index } = data.faces[face];
        hit = {
            face,
            depth: z,
            point,
            record: { occurrence, part, face_index, point_mm: point.map((n) => Number(n.toFixed(5))) },
        };
    }
    return hit;
}
function pick(clientX, clientY) {
    const box = canvas.getBoundingClientRect();
    const x = ((clientX - box.left) * canvas.width) / box.width;
    const y = ((clientY - box.top) * canvas.height) / box.height;
    const c = camera();
    const projected = vertices.map((p) => project(p, c));
    let hit = hitAt(x, y, c, projected);
    if (measureMode() === "distance" && el("measure-snap").checked) {
        hit = nearestVisibleVertex(hit, x, y, c, projected) ?? hit;
    }
    select(hit);
    if (measureMode() !== "off") measureHit(hit);
}
let publish = Promise.resolve();
function select(hit) {
    if (selected) occurrences.get(selected.record.occurrence)?.row?.removeAttribute("aria-current");
    selected = hit;
    if (hit) occurrences.get(hit.record.occurrence)?.row?.setAttribute("aria-current", "true");
    el("selection").hidden = !hit || measureMode() !== "off";
    if (hit) {
        const { occurrence, part, face_index, point_mm } = hit.record;
        el("occurrence").textContent = occurrence === part ? occurrence : occurrence + " · " + part;
        el("face-index").textContent = "Face " + face_index;
        el("coords").textContent = pointText(point_mm, occurrence);
        el("copy").textContent = "Copy selection";
    }
    if (data.revision) {
        const body = JSON.stringify({ revision: data.revision, selection: hit?.record ?? null });
        publish = publish
            .then(async () => {
                const r = await fetch("/selection", {
                    method: "POST",
                    headers: { "Content-Type": "application/json" },
                    body,
                });
                if (!r.ok) throw Error(await r.text());
            })
            .catch((error) => {
                if (selected === hit) {
                    liveProblem = "Selection could not be shared: " + error.message;
                    notice();
                }
            });
    }
    schedule();
}

const nativeOccurrences = new Map((data.occurrences ?? []).map((item) => [item.path, item]));
const drawingSheets = new Map();
for (const row of data.dimensions ?? []) {
    if (!drawingSheets.has(row.drawing)) drawingSheets.set(row.drawing, new Map());
    const sheet = drawingSheets.get(row.drawing);
    if (!sheet.has(row.occurrence)) sheet.set(row.occurrence, []);
    sheet.get(row.occurrence).push(row);
}
let dimensionBounds = data.bounds;
let visibleDrawingRows = [];
let measurements = [];
let firstPick = null;
function ownersVisible(row) {
    return (row.owners ?? []).every((path) => occurrences.get(path)?.visible);
}
function option(label, value) {
    const item = document.createElement("option");
    item.textContent = label;
    item.value = value;
    return item;
}
function configureDimensions() {
    const menu = el("dimension-sheet");
    for (const drawing of drawingSheets.keys()) menu.append(option(drawing, drawing));
    if (!drawingSheets.size) {
        menu.options[0].textContent = "No dimensioned drawings";
        menu.disabled = true;
    }
    const warnings = data.dimensionWarnings ?? [];
    if (warnings.length) {
        const details = el("dimension-warnings");
        details.hidden = false;
        details.querySelector("summary").textContent =
            "Drawing dimensions unavailable on " + warnings.length + (warnings.length === 1 ? " sheet" : " sheets");
        for (const warning of warnings) {
            const item = document.createElement("li");
            item.textContent = warning.drawing + " · " + warning.message;
            details.querySelector("ul").append(item);
        }
    }
    updateDrawingChoices();
    updateMeasureControls();
}
function updateDrawingChoices(prefer) {
    const sheet = drawingSheets.get(el("dimension-sheet").value);
    const input = el("dimension-occurrence");
    const want = prefer ?? input.value;
    const visible = sheet ? Array.from(sheet).filter(([, rows]) => rows.some(ownersVisible)) : [];
    input.replaceChildren();
    for (const [path] of visible) input.append(option(path || document.querySelector("h1").textContent, path));
    if (visible.some(([id]) => id === want)) input.value = want;
    el("dimension-instance-field").hidden = !sheet || (sheet.size <= 1 && visible.length > 0);
    if (sheet && visible.length === 0) input.append(option("No visible occurrences", ""));
    input.disabled = visible.length < 2;
    el("dimension-link").disabled = !visible.length;
    el("dimension-link-status").hidden = true;
    visibleDrawingRows = (sheet?.get(input.value) ?? []).filter(ownersVisible).map(displayDrawing).filter(Boolean);
    schedule();
}
function dimensionLinkStatus(message) {
    const status = el("dimension-link-status");
    status.textContent = message;
    status.hidden = false;
}
function applyDimensionLink(previous) {
    const params = new URLSearchParams(location.hash.slice(1));
    const menu = el("dimension-sheet");
    if (!params.has("drawing")) {
        if (previous?.has("drawing")) {
            menu.value = "";
            el("dimension-overall").checked = true;
            updateDrawingChoices();
            fit();
        }
        return;
    }
    const id = params.get("drawing"), path = params.get("drawingOccurrence");
    const sheet = drawingSheets.get(id);
    const available = sheet && (path === null || sheet.get(path)?.some(ownersVisible));
    menu.value = available ? id : "";
    el("dimension-overall").checked = params.get("overall") !== "0";
    updateDrawingChoices(path ?? undefined);
    if (!available) dimensionLinkStatus("The linked drawing or occurrence is unavailable in this model.");
    dimensionsPanel(true);
    fit();
}
function currentViewUrl() {
    const url = new URL(location.href), params = new URLSearchParams(url.hash.slice(1));
    writeExplodeFragment(params);
    if (cut) params.set("section", [["x","y","z"][cut.axis], el("section-position").value, cutSign() < 0 ? "higher" : "lower"].join(","));
    else params.delete("section");
    const sheet = el("dimension-sheet").value;
    for (const key of ["drawing", "drawingOccurrence", "overall"]) params.delete(key);
    if (sheet && !el("dimension-link").disabled) {
        params.set("drawing", sheet);
        const path = el("dimension-occurrence").value;
        if (path) params.set("drawingOccurrence", path);
        if (!el("dimension-overall").checked) params.set("overall", "0");
    }
    const visible = Array.from(occurrences.values()).filter(o => o.visible);
    params.delete("show");
    if (visible.length && visible.length < occurrences.size)
        for (const o of visible) params.append("show",o.path);
    if (!el("dimension-overall").checked) params.set("overall","0");
    const focalPoint = target.map((v,k)=>v*radius+center[k]);
    const detail = [...focalPoint, halfSpan*radius/zoom, yaw*180/Math.PI, pitch*180/Math.PI];
    params.set("detail",detail.map(v=>Number(v.toPrecision(12))).join(","));
    if (perspective) params.set("projection","perspective"); else params.delete("projection");
    url.hash = params.toString();
    return url.href;
}
function updateDimensionBounds() {
    if (motionActive) {
        dimensionBounds=null;
        el("bounds").textContent="Motion preview";
        return;
    }
    let bounds = newBounds();
    let count = 0;
    for (const owner of occurrences.values()) {
        if (!owner.visible) continue;
        count++;
        const native = nativeOccurrences.get(owner.path)?.bounds_mm;
        if (native) {
            addToBounds(bounds, displayPoint(native.slice(0, 3), owner.path));
            addToBounds(bounds, displayPoint(native.slice(3), owner.path));
        } else {
            const world = owner.bounds.map((x, k) => x * radius + center[k % 3]);
            addToBounds(bounds, world.slice(0, 3));
            addToBounds(bounds, world.slice(3));
        }
    }
    dimensionBounds = count === 0 ? null : count === occurrences.size ? displayBounds : bounds;
    el("bounds").textContent = dimensionBounds
        ? [0, 1, 2].map((k) => formatViewerMillimetres(dimensionBounds[k + 3] - dimensionBounds[k])).join(" × ") + " mm"
        : "No visible bounds";
}
function dimensionsPanel(open) {
    setPanelVisibility("dimensions", open);
    if (open) {
        el("dimensions-close").focus();
    } else {
        el("dimensions-open").focus();
    }
}
function measureMode() {
    return el("measure-mode").value;
}
function mm(value) {
    return formatViewerMillimetres(value) + " mm";
}
function updateMeasureControls(message) {
    const mode = measureMode();
    const active = mode !== "off";
    canvas.dataset.measuring = String(active);
    el("selection").hidden = !selected || active;
    el("measure-active").hidden = !active;
    el("measure-snap-field").hidden = mode !== "distance";
    const method = {
        distance: "Vertices use exact model coordinates. Other surface picks follow the display mesh.",
        diameter: "Measures the diameter of the native cylindrical surface.",
        parallel: "Measures perpendicular spacing between the two supporting planes.",
    };
    el("measure-method").textContent = method[mode] ?? "";
    el("measure-method").hidden = !active;
    const instructions = {
        distance: firstPick ? "Pick the second point." : "Pick the first point.",
        diameter: "Pick a cylindrical side face.",
        parallel: firstPick ? "Pick a second, parallel face." : "Pick the first planar face.",
    };
    el("measure-prompt").textContent = message ?? instructions[mode] ?? "";
    el("measure-clear").hidden = !measurements.length && !firstPick;
    schedule();
}
function renderMeasurements() {
    const list = el("measure-results");
    list.replaceChildren();
    for (const m of measurements.map(displayMeasurement)) {
        const row = document.createElement("li");
        const title = document.createElement("strong");
        title.textContent = m.name + " · " + m.label;
        const detail = document.createElement("small");
        detail.textContent = m.source + (ownersVisible(m) ? "" : " · Geometry hidden");
        row.append(title, detail);
        list.append(row);
    }
}
function setMeasureMode(value) {
    el("measure-mode").value = value;
    firstPick = null;
    updateMeasureControls();
}
function nearestVisibleVertex(initialHit, x, y, c, projected) {
    // Only commit native vertices whose screen ray reaches their actual depth.
    // Occluded back corners can project onto the same pixels as a near face.
    const snapPixels = (10 * canvas.width) / canvas.clientWidth;
    const candidates = [];
    for (const item of nativeOccurrences.values()) {
        if (!occurrences.get(item.path)?.visible) continue;
        if (initialHit && initialHit.record.occurrence !== item.path) continue;
        for (const point of item.vertices_mm) {
            const displayed = local(displayPoint(point, item.path));
            if (cut && cutSide(displayed) > 1e-8) continue;
            const screen = project(displayed, c);
            const d = Math.hypot(screen[0] - x, screen[1] - y);
            if (d <= snapPixels) candidates.push({ point, screen, path: item.path, d });
        }
    }
    candidates.sort((a, b) => a.d - b.d || a.screen[2] - b.screen[2]);
    for (const v of candidates) {
        const surface = hitAt(v.screen[0], v.screen[1], c, projected);
        if (!surface || surface.record.occurrence !== v.path) continue;
        if (Math.abs(surface.depth - v.screen[2]) > 1e-6 / radius + 1e-8) continue;
        return { ...surface, point: v.point, snapped: true, record: { ...surface.record, point_mm: v.point } };
    }
    return null;
}
function planePoint(point, surface) {
    const n = unit(surface.normal);
    const offset = dot(sub(point, surface.origin_mm), n);
    return point.map((x, k) => x - offset * n[k]);
}
function finishMeasurement(name, kind, start, end, value, source, owners, approximate = false, normal = null) {
    const prefix = approximate ? "≈" : kind === "diameter" ? "Ø" : "";
    const label = prefix + mm(value);
    measurements.push({ name, kind, start, end, label, value_mm: value, source, owners, normal });
    firstPick = null;
    renderMeasurements();
    updateMeasureControls(
        name + " " + label + ". " + (measureMode() === "diameter" ? "Pick another cylinder." : "Pick a new pair."),
    );
}
function measureHit(hit) {
    if (!hit) {
        updateMeasureControls("No visible geometry at that point. Pick again.");
        return;
    }
    const path = hit.record.occurrence;
    const surface = data.faces[hit.face].surface;
    switch (measureMode()) {
        case "distance": {
            const source = hit.snapped ? "Vertex" : "Mesh surface";
            if (!firstPick) {
                firstPick = { point: hit.point, source, path, face: hit.face };
                updateMeasureControls(source + " selected. Pick the second point.");
                return;
            }
            const delta = sub(hit.point, firstPick.point);
            const components = ["X", "Y", "Z"].map((k, i) => "Δ" + k + " " + mm(delta[i])).join(" · ");
            finishMeasurement(
                "Distance",
                "linear",
                firstPick.point,
                hit.point,
                Math.hypot(...delta),
                firstPick.source + " → " + source + " · " + components,
                [firstPick.path, path],
                firstPick.source !== "Vertex" || !hit.snapped,
            );
            break;
        }
        case "diameter": {
            if (surface?.kind !== "cylinder") {
                updateMeasureControls("Pick a cylindrical side face to measure its diameter.");
                return;
            }
            const axis = unit(surface.axis);
            const axial = dot(sub(hit.point, surface.origin_mm), axis);
            const centre = surface.origin_mm.map((x, k) => x + axial * axis[k]);
            const radial = unit(sub(hit.point, centre));
            const r = surface.diameter_mm / 2;
            const start = centre.map((x, k) => x + r * radial[k]);
            const end = centre.map((x, k) => x - r * radial[k]);
            finishMeasurement(
                "Diameter",
                "diameter",
                start,
                end,
                surface.diameter_mm,
                path + " · Native cylindrical surface",
                [path],
            );
            break;
        }
        case "parallel": {
            if (surface?.kind !== "plane") {
                updateMeasureControls("Pick a planar face.");
                return;
            }
            const point = planePoint(hit.point, surface);
            if (!firstPick) {
                firstPick = { point, surface, path, face: hit.face };
                updateMeasureControls();
                return;
            }
            if (firstPick.face === hit.face) {
                updateMeasureControls("Pick a different planar face.");
                return;
            }
            const n = unit(firstPick.surface.normal);
            if (Math.hypot(...cross(n, unit(surface.normal))) > 1e-8) {
                updateMeasureControls("Plane directions differ. Pick a parallel second face.");
                return;
            }
            const spacing = dot(sub(point, firstPick.point), n);
            const start = point.map((x, k) => x - spacing * n[k]);
            finishMeasurement(
                "Plane spacing",
                "linear",
                start,
                point,
                Math.abs(spacing),
                firstPick.path + " → " + path + " · Native supporting planes",
                [firstPick.path, path],
                false,
                n,
            );
            break;
        }
    }
}

const axes = [
    ["right", "+X", [1, 0, 0], "#e6a498"],
    ["left", "−X", [-1, 0, 0], "#e6a498"],
    ["back", "+Y", [0, 1, 0], "#a7c69a"],
    ["front", "−Y", [0, -1, 0], "#a7c69a"],
    ["top", "+Z", [0, 0, 1], "#8ebae1"],
    ["bottom", "−Z", [0, 0, -1], "#8ebae1"],
].map(([name, label, direction, color]) => {
    const button = document.createElement("button"),
        line = document.createElement("span");
    button.type = "button";
    button.className = "axis";
    button.id = "camera-" + name;
    button.textContent = label;
    button.title = name[0].toUpperCase() + name.slice(1) + " (" + label + ")";
    button.setAttribute("aria-label", button.title);
    button.addEventListener("click", () => setView(name));
    line.className = "axis-line";
    line.setAttribute("aria-hidden", "true");
    line.style.setProperty("--axis", color);
    button.style.setProperty("--axis", color);
    el("gizmo").append(line, button);
    return { name, direction, button, line };
});
function updateGizmo() {
    const c = basis();
    const dots = axes.map((axis) => ({
        ...axis,
        x: 35 * dot(axis.direction, c.right),
        y: -35 * dot(axis.direction, c.up),
        depth: dot(axis.direction, c.forward),
    }));
    // At an axis-aligned view the two facing handles project to the same point.
    for (let pass = 0; pass < 10; pass++) {
        let separated = true;
        for (let i = 0; i < dots.length; i++)
            for (let j = i + 1; j < dots.length; j++) {
                const a = dots[i],
                    b = dots[j],
                    dx = b.x - a.x,
                    dy = b.y - a.y,
                    d = Math.hypot(dx, dy);
                if (d >= 23.9) continue;
                const move = (24 - d) / 2,
                    ux = d > 0.01 ? dx / d : 1,
                    uy = d > 0.01 ? dy / d : 0;
                a.x -= ux * move;
                a.y -= uy * move;
                b.x += ux * move;
                b.y += uy * move;
                separated = false;
            }
        if (separated) break;
    }
    for (const { button, line, x, y, depth } of dots) {
        button.style.transform = `translate(calc(-50% + ${x}px),calc(-50% + ${y}px))`;
        button.style.zIndex = String(10 + Math.round(depth * 5));
        button.dataset.rear = String(depth < -0.01);
        button.setAttribute("aria-pressed", String(depth > 1 - 1e-8));
        line.style.width = Math.hypot(x, y) + "px";
        line.style.transform = `rotate(${Math.atan2(y, x)}rad)`;
    }
}
function syncVisibility() {
    let count = 0,
        matched = 0;
    const query = el("objects-search").value.toLowerCase().trim();
    for (const o of occurrences.values()) {
        o.checkbox.checked = o.visible;
        o.row.hidden = !`${o.path} ${o.part}`.toLowerCase().includes(query);
        if (!o.row.hidden) matched++;
        if (o.visible) count++;
    }
    el("objects-summary").textContent = matched ? `${count} of ${occurrences.size} visible` : "No matching occurrences";
    el("statistics").textContent = `${count}/${occurrences.size} visible · ${data.faces.length} faces`;
    el("objects-show-all").disabled = count === occurrences.size;
    el("fit").disabled = !count;
    if (selected && !occurrences.get(selected.record.occurrence).visible) select(null);
    if (firstPick && !occurrences.get(firstPick.path)?.visible) {
        firstPick = null;
        updateMeasureControls();
    }
    updateDimensionBounds();
    updateDrawingChoices();
    renderMeasurements();
    updateCutSummary();
    schedule();
}
function createRows() {
    const sorted = Array.from(occurrences.values()).sort((a, b) => a.path.localeCompare(b.path));
    for (const o of sorted) {
        const row = document.createElement("div"),
            label = document.createElement("label"),
            check = document.createElement("input");
        const swatch = document.createElement("span"),
            description = document.createElement("span"),
            path = document.createElement("span"),
            part = document.createElement("small");
        row.className = "row";
        row.dataset.occurrence = o.path;
        check.type = "checkbox";
        check.dataset.visible = o.path;
        check.setAttribute("aria-label", "Show " + o.path);
        check.addEventListener("change", () => {
            o.visible = check.checked;
            syncVisibility();
        });
        swatch.className = "swatch";
        swatch.style.background = `rgb(${o.color.join(",")})`;
        path.className = "path";
        path.textContent = o.path;
        description.append(path);
        if (o.part !== o.path) {
            part.className = "part";
            part.textContent = o.part;
            description.append(part);
        }
        const solo = document.createElement("button");
        solo.type = "button";
        solo.className = "small";
        solo.textContent = "Isolate";
        solo.dataset.isolate = o.path;
        solo.setAttribute("aria-label", "Isolate " + o.path);
        solo.addEventListener("click", () => {
            for (const other of occurrences.values()) other.visible = other === o;
            syncVisibility();
        });
        label.append(check, swatch, description);
        row.append(label, solo);
        el("objects-list").append(row);
        o.row = row;
        o.checkbox = check;
    }
    syncVisibility();
}
function panel(open) {
    setPanelVisibility("objects", open);
    if (open) {
        el("objects-search").focus();
    } else el("objects-open").focus();
}
function setMode(value) {
    mode = value;
    for (const button of document.querySelectorAll("[data-render-mode]"))
        button.setAttribute("aria-pressed", String(button.dataset.renderMode === mode));
    schedule();
}
function pan(dx, dy) {
    framed = false;
    const c = basis(),
        amount = (2 * halfSpan) / zoom / Math.max(1, canvas.clientHeight);
    target = target.map((n, k) => n + amount * (-dx * c.right[k] + dy * c.up[k]));
    schedule();
}
function magnify(factor) {
    framed = false;
    zoom = clamp(zoom * factor, 0.025, 150);
    schedule();
}
function gestures() {
    const pointers = new Map();
    canvas.addEventListener("contextmenu", (e) => e.preventDefault());
    canvas.addEventListener("pointerdown", (e) => {
        if (e.button > 2) return;
        e.preventDefault();
        canvas.focus({ preventScroll: true });
        canvas.setPointerCapture(e.pointerId);
        const pointer = {
            startX: e.clientX,
            startY: e.clientY,
            x: e.clientX,
            y: e.clientY,
            click: e.button === 0 && !e.shiftKey,
        };
        pointers.set(e.pointerId, pointer);
        if (pointers.size > 1) for (const p of pointers.values()) p.click = false;
    });
    canvas.addEventListener("pointermove", (e) => {
        const p = pointers.get(e.pointerId);
        if (!p) return;
        if (p.click && Math.hypot(e.clientX - p.startX, e.clientY - p.startY) < 3) return;
        p.click = false;
        const dx = e.clientX - p.x,
            dy = e.clientY - p.y;
        const other = Array.from(pointers.values()).find((other) => other !== p);
        if (other) {
            const old = Math.hypot(p.x - other.x, p.y - other.y),
                now = Math.hypot(e.clientX - other.x, e.clientY - other.y);
            if (old > 1 && now > 1) magnify(now / old);
            pan(dx / 2, dy / 2);
        } else if ((e.buttons & 6) !== 0 || e.shiftKey) {
            pan(dx, dy);
        } else {
            framed = false;
            yaw -= dx * 0.006;
            pitch = clamp(pitch + dy * 0.006, -halfPi, halfPi);
            el("view").value = "custom";
            schedule();
        }
        p.x = e.clientX;
        p.y = e.clientY;
    });
    canvas.addEventListener("pointerup", (e) => {
        const p = pointers.get(e.pointerId);
        if (p?.click && Math.hypot(e.clientX - p.startX, e.clientY - p.startY) < 3) pick(e.clientX, e.clientY);
        pointers.delete(e.pointerId);
    });
    for (const event of ["pointercancel", "lostpointercapture"])
        canvas.addEventListener(event, (e) => pointers.delete(e.pointerId));
    canvas.addEventListener(
        "wheel",
        (e) => {
            e.preventDefault();
            const units = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? canvas.clientHeight : 1;
            magnify(Math.exp(-clamp(e.deltaY * units * 0.001, -1, 1)));
        },
        { passive: false },
    );
}
function restore() {
    try {
        const key = stateKey(),
            raw = sessionStorage.getItem(key);
        if (!raw) return;
        sessionStorage.removeItem(key);
        const s = JSON.parse(raw);
        if (
            ![s.yaw, s.pitch, s.halfSpan, s.zoom].every(Number.isFinite) ||
            !Array.isArray(s.target) ||
            s.target.length !== 3 ||
            !s.target.every(Number.isFinite) ||
            s.halfSpan <= 0 ||
            s.zoom <= 0
        )
            return;
        yaw = s.yaw;
        pitch = clamp(s.pitch, -halfPi, halfPi);
        target = s.target;
        halfSpan = s.halfSpan;
        fitWithDimensions = Boolean(s.fitWithDimensions);
        framed = s.framed === true;
        if (
            Array.isArray(s.fitExtents) &&
            s.fitExtents.length === 3 &&
            s.fitExtents.every((n) => Number.isFinite(n) && n >= 0)
        ) {
            fitExtents = s.fitExtents;
        }
        zoom = s.zoom;
        el("view").value = Object.hasOwn(views, s.view) ? s.view : "custom";
        perspective = s.perspective === true;
        el("projection").value = perspective ? "perspective" : "orthographic";
        if (["solid", "edges", "wireframe"].includes(s.mode)) setMode(s.mode);
        const hidden = new Set(Array.isArray(s.hidden) ? s.hidden : []);
        for (const o of occurrences.values()) o.visible = !hidden.has(o.path);
        if (s.dimensions) {
            el("dimension-overall").checked = s.dimensions.overall !== false;
            el("dimension-sheet").value = drawingSheets.has(s.dimensions.sheet) ? s.dimensions.sheet : "";
            el("measure-snap").checked = s.dimensions.snap !== false;
        }
        syncVisibility();
        restoreExploded(s.exploded);
        if (s.dimensions?.occurrence) updateDrawingChoices(s.dimensions.occurrence);
        if (s.section && Number.isInteger(s.section.axis) && s.section.axis >= 0 && s.section.axis < 3) {
            el("section-reverse").checked = s.section.reverse === true;
            setCut(s.section.axis, s.section.position_mm);
        }
        if (s.explodeOpen && activePreset) setPanelVisibility("explode", true);
        else if (s.sectionOpen) sectionPanel(true);
        else if (s.dimensions?.open) dimensionsPanel(true);
        else if (s.panel) panel(true);
        return true;
    } catch {
        /* Storage can be disabled in private or sandboxed browser windows. */
    }
}
function stateKey() {
    return "cadex-view:" + location.pathname + ":" + document.querySelector("h1").textContent;
}
function live() {
    if (!data.revision) {
        applyExplodeLink();
        applySectionLink();
        applyReviewVisibility();
        applyDimensionLink();
        applyDetailCamera();
        el("connection").textContent = "Offline model";
        return;
    }
    if (!restore()) {
        applyExplodeLink();
        applySectionLink();
        applyReviewVisibility();
        applyDimensionLink();
        applyDetailCamera();
    }
    const status = el("connection"),
        dot = el("connection-dot");
    const active = "Live · " + data.revision.slice(0, 8);
    status.textContent = active;
    dot.dataset.state = "live";
    async function refresh() {
        try {
            const response = await fetch("/status", { cache: "no-store" });
            if (!response.ok) throw Error(response.statusText);
            const state = await response.json();
            if (state.revision !== data.revision) {
                const hidden = Array.from(occurrences.values())
                    .filter((o) => !o.visible)
                    .map((o) => o.path);
                try {
                    sessionStorage.setItem(
                        stateKey(),
                        JSON.stringify({
                            target,
                            yaw,
                            pitch,
                            zoom,
                            halfSpan,
                            fitExtents,
                            fitWithDimensions,
                            framed,
                            view: el("view").value,
                            perspective,
                            mode,
                            hidden,
                            panel: !el("objects-panel").hidden,
                            sectionOpen: !el("section-panel").hidden,
                            explodeOpen: !el("explode-panel").hidden,
                            exploded: activePreset
                                ? { drawing: activePreset.drawing, scope: activePreset.scope, percent: separation }
                                : null,
                            section: cut
                                ? {
                                      axis: cut.axis,
                                      position_mm: cut.at * radius + center[cut.axis],
                                      reverse: cutSign() < 0,
                                  }
                                : null,
                            dimensions: {
                                overall: el("dimension-overall").checked,
                                sheet: el("dimension-sheet").value,
                                occurrence: el("dimension-occurrence").value,
                                snap: el("measure-snap").checked,
                                open: !el("dimensions-panel").hidden,
                            },
                        }),
                    );
                } catch {}
                location.reload();
                return;
            }
            liveProblem = state.error || "";
            status.textContent = liveProblem ? "Rebuild failed · last valid model" : active;
            dot.dataset.state = liveProblem ? "error" : "live";
        } catch {
            status.textContent = "Reconnecting";
            dot.dataset.state = "error";
            liveProblem = "Live viewer disconnected. Retrying…";
        }
        notice();
        setTimeout(refresh, 800);
    }
    setTimeout(refresh, 800);
}
el("objects-open").onclick = () => panel(el("objects-panel").hidden);
el("objects-close").onclick = () => panel(false);
el("dimensions-open").onclick = () => dimensionsPanel(el("dimensions-panel").hidden);
el("section-open").onclick = () => sectionPanel(el("section-panel").hidden);
el("section-close").onclick = () => sectionPanel(false);
el("section-axis").onchange = () => setCut(Number(el("section-axis").value));
el("section-position").onchange = () => {
    const number = el("section-position");
    if (!number.value || !number.validity.valid) {
        number.reportValidity();
        return;
    }
    setCut(cut.axis, number.valueAsNumber);
};
el("section-slide").oninput = () => {
    const axis = cut.axis;
    setCut(
        axis,
        displayBounds[axis] +
            ((displayBounds[axis + 3] - displayBounds[axis]) * el("section-slide").valueAsNumber) / 1000,
    );
};
el("section-link").onclick = async () => {
    if (!cut) return;
    const link = currentViewUrl();
    try {
        await navigator.clipboard.writeText(link);
        el("section-summary").textContent = "Section link copied";
    } catch {
        window.prompt("Copy section link", link);
    }
};
el("section-reverse").onchange = () => setCut(cut.axis, cut.at * radius + center[cut.axis]);
el("dimensions-close").onclick = () => dimensionsPanel(false);
el("dimension-link").onclick = async () => {
    const link = currentViewUrl();
    try {
        await navigator.clipboard.writeText(link);
        dimensionLinkStatus("Dimension view link copied");
    } catch {
        window.prompt("Copy dimension view link", link);
    }
};
el("dimension-overall").onchange = () => {
    if (framed) fit();
    else schedule();
};
el("dimension-sheet").onchange = () => {
    updateDrawingChoices(selected?.record.occurrence);
    fit();
};
el("dimension-occurrence").onchange = () => {
    updateDrawingChoices(el("dimension-occurrence").value);
    fit();
};
el("measure-mode").onchange = (event) => {
    setMeasureMode(event.target.value);
    if (measureMode() !== "off" && matchMedia("(max-width: 620px), (max-height: 440px)").matches) {
        dimensionsPanel(false);
        canvas.focus({ preventScroll: true });
    }
};
el("measure-done").onclick = () => setMeasureMode("off");
el("measure-clear").onclick = () => {
    measurements = [];
    firstPick = null;
    renderMeasurements();
    updateMeasureControls();
};
el("objects-search").oninput = syncVisibility;
el("objects-show-all").onclick = () => {
    for (const o of occurrences.values()) o.visible = true;
    syncVisibility();
};
for (const button of document.querySelectorAll("[data-render-mode]"))
    button.onclick = () => setMode(button.dataset.renderMode);
el("view").onchange = (e) => setView(e.target.value);
el("projection").onchange = (e) => {
    perspective = e.target.value === "perspective";
    if (framed) fit();
    else schedule();
};
el("fit").onclick = fit;
el("clear").onclick = () => select(null);
el("copy").onclick = async () => {
    if (!selected) return;
    const text = JSON.stringify(selected.record);
    try {
        await navigator.clipboard.writeText(text);
        el("copy").textContent = "Copied";
    } catch {
        window.prompt("Copy selection", text);
    }
};
document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") {
        if (firstPick) {
            firstPick = null;
            updateMeasureControls();
        } else if (!el("motion-panel").hidden) el("motion-close").click();
        else if (!el("explode-panel").hidden) setPanelVisibility("explode", false);
        else if (!el("section-panel").hidden) sectionPanel(false);
        else if (!el("dimensions-panel").hidden) dimensionsPanel(false);
        else if (!el("objects-panel").hidden) panel(false);
        else if (measureMode() !== "off") setMeasureMode("off");
        else select(null);
    } else if (
        e.key.toLowerCase() === "f" &&
        !e.ctrlKey &&
        !e.metaKey &&
        !e.altKey &&
        !["INPUT", "SELECT"].includes(e.target.tagName)
    ) {
        e.preventDefault();
        fit();
    }
});
initRenderer();
configureDimensions();
createRows();
configureExploded();
configureMotion();
fit();
gestures();
live();
new ResizeObserver(resize).observe(canvas);
schedule();
