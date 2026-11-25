function formatViewerMillimetres(value) {
    if (value !== 0 && Math.abs(value) < 0.001) return Number(value.toPrecision(3));
    return Number(value.toFixed(3));
}

// The CAD scene is in millimetres. Only witness offsets, arrows and text use screen pixels.
function drawDimensionOverlay({ svg, canvas, projectWorld, bounds, authored, measured, pendingPoint }) {
    const width = canvas.clientWidth, height = canvas.clientHeight;
    if (!width || !height) return;
    svg.setAttribute("viewBox", `0 0 ${width} ${height}`);
    const layer = document.createDocumentFragment();
    const labelLayer = document.createDocumentFragment();
    const labels = [];
    const colors = { overall: "#95dfd9", drawing: "#cbd4ff", measure: "#ffd294" };
    function element(parent, name, attributes) {
        const node = document.createElementNS("http://www.w3.org/2000/svg", name);
        for (const [key, val] of Object.entries(attributes)) node.setAttribute(key, val);
        parent.appendChild(node);
        return node;
    }
    function screen(point) {
        const p = projectWorld(point);
        if (!p || !p.every(Number.isFinite) || p[2] <= 0) return null;
        return [p[0] * width / canvas.width, p[1] * height / canvas.height];
    }
    const add = (p, v, scale) => [p[0] + v[0] * scale, p[1] + v[1] * scale];
    const midpoint = (a, b) => [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
    function group(source, kind, label) {
        return element(layer, "g", {class: "cad-dimension", "data-source": source, "data-kind": kind,
            "data-label": label, color: colors[source], stroke: "currentColor", fill: "none",
            "stroke-linecap": "round", "stroke-linejoin": "round", "stroke-width": 1.35});
    }
    function line(g, a, b, opacity = 1) {
        element(g, "line", {x1: a[0], y1: a[1], x2: b[0], y2: b[1], opacity});
    }
    function pin(g, p) {
        element(g, "circle", {cx: p[0], cy: p[1], r: 3, fill: "#19252a"});
    }
    function arrow(g, p, toward, length) {
        const normal = [-toward[1], toward[0]], base = add(p, toward, length);
        const a = add(base, normal, 2.4), b = add(base, normal, -2.4);
        element(g, "polygon", {points: [p, a, b].map(pt => pt.join(",")).join(" "), fill: "currentColor", stroke: "none"});
    }
    function dimensionLine(g, a, b) {
        const dx = b[0] - a[0], dy = b[1] - a[1], length = Math.hypot(dx, dy);
        if (length < 2) return;
        const direction = [dx / length, dy / length];
        line(g, a, b);
        arrow(g, a, direction, Math.min(7, length / 3));
        arrow(g, b, direction.map(v => -v), Math.min(7, length / 3));
    }
    function label(g, value, anchor) {
        // Pick the closest free text position, preserving the connection to the CAD point.
        if (anchor[0] < -12 || anchor[0] > width + 12 || anchor[1] < -12 || anchor[1] > height + 12) return;
        const half = Math.max(1, Math.min(width / 2 - 2, (measureText(value) + 14) / 2));
        const x = Math.max(half + 2, Math.min(width - half - 2, anchor[0]));
        let placement, best = Infinity;
        for (let i = 0; i <= labels.length * 2 + 2; i++) {
            const offset = Math.ceil(i / 2) * 22 * (i % 2 ? -1 : 1);
            const y = Math.max(12, Math.min(height - 12, anchor[1] + offset));
            const overlap = labels.reduce((total, other) => total + Math.max(0, Math.min(x + half, other.right) -
                Math.max(x - half, other.left)) * Math.max(0, 22 - Math.abs(y - other.y)), 0);
            const score = overlap * 10 + Math.abs(y - anchor[1]);
            if (score < best) { best = score; placement = y; }
            if (!overlap) break;
        }
        labels.push({left: x - half - 2, right: x + half + 2, y: placement});
        if (Math.abs(x - anchor[0]) > half + 1 || Math.abs(placement - anchor[1]) > 12) {
            line(g, anchor, [x, placement], 0.75);
        }
        const title = element(labelLayer, "g", {class: "dimension-label", "data-label": value, color: g.getAttribute("color")});
        element(title, "rect", {x: x - half, y: placement - 9.5, width: 2 * half, height: 19,
            rx: 4, fill: "#142128", "fill-opacity": 0.95, stroke: "currentColor", "stroke-opacity": 0.55, "stroke-width": 0.8});
        element(title, "text", {x, y: placement, dy: "0.35em", "text-anchor": "middle", fill: "currentColor",
            "font-family": "system-ui, sans-serif", "font-size": 12, "font-weight": 600}).textContent = value;
    }
    function measureText(value) {
        // Canvas text metrics also work when the SVG group is still detached.
        const ctx = drawDimensionOverlay.textContext ??= document.createElement("canvas").getContext("2d");
        ctx.font = "600 12px system-ui, sans-serif";
        return ctx.measureText(value).width;
    }
    if (bounds && bounds.length === 6 && bounds.every(Number.isFinite)) {
        const center = screen([0, 1, 2].map(i => (bounds[i] + bounds[i + 3]) / 2));
        for (let axis = 0; center && axis < 3; axis++) {
            const others = [0, 1, 2].filter(i => i !== axis);
            let best = null;
            for (let mask = 0; mask < 4; mask++) {
                const start = bounds.slice(0, 3);
                others.forEach((i, bit) => { if (mask & (1 << bit)) start[i] = bounds[i + 3]; });
                const end = start.slice();
                end[axis] = bounds[axis + 3];
                const a = screen(start), b = screen(end);
                if (!a || !b) continue;
                const dx = b[0] - a[0], dy = b[1] - a[1], length = Math.hypot(dx, dy);
                if (length < 7) continue;
                const outward = [-dy / length, dx / length], mid = midpoint(a, b);
                const distance = (mid[0] - center[0]) * outward[0] + (mid[1] - center[1]) * outward[1];
                if (distance < 0) { outward[0] *= -1; outward[1] *= -1; }
                const target = add(mid, outward, 23);
                const room = Math.min(target[0] - 38, width - target[0] - 38,
                    target[1] - 12, height - target[1] - 12);
                // Prefer lower horizontal dimensions and the right-hand vertical dimension when tied.
                const score = Math.abs(distance) + 4 * Math.min(0, room) + 0.03 * (outward[0] + outward[1]);
                if (!best || score > best.score) best = {a, b, outward, score};
            }
            if (!best) continue;
            const {a, b, outward} = best, axisName = "XYZ"[axis];
            const extent = bounds[axis + 3] - bounds[axis];
            const value = `${axisName} ${formatViewerMillimetres(extent)} mm`;
            const g = group("overall", "linear", value);
            g.setAttribute("data-axis", axisName);
            for (const p of [a, b]) line(g, add(p, outward, 2), add(p, outward, 27), 0.72);
            const start = add(a, outward, 23), end = add(b, outward, 23);
            dimensionLine(g, start, end);
            label(g, value, midpoint(start, end));
        }
    }
    for (const row of authored || []) {
        const anchor = screen(row.labelPoint);
        if (!anchor) continue;
        const g = group("drawing", row.kind, row.label);
        for (const points of row.lines) {
            let segment = [];
            function flush() {
                if (segment.length > 1) element(g, "polyline", {points: segment.join(" ")});
                segment = [];
            }
            for (const point of points) {
                const p = screen(point);
                if (p) segment.push(p.join(","));
                else flush();
            }
            flush();
        }
        label(g, row.label, anchor);
    }
    for (const row of measured || []) {
        const a = screen(row.start), b = screen(row.end);
        if (!a || !b) continue;
        const g = group("measure", row.kind, row.label);
        dimensionLine(g, a, b);
        pin(g, a);
        pin(g, b);
        label(g, row.label, add(midpoint(a, b), [0, -1], 14));
    }
    if (pendingPoint) {
        const p = screen(pendingPoint);
        if (p) pin(group("measure", "pending", ""), p);
    }
    svg.replaceChildren(layer, labelLayer);
}
