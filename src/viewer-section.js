/* Principal-plane cut geometry in the viewer's normalized model coordinates.
 * A cap is made independently for each occurrence to preserve bores and touching parts. */
function buildViewerSection(vertices, indices, faceIndices, owners, axis, at) {
    const u = (axis + 1) % 3,
        v = (axis + 2) % 3;
    const byOwner = new Map();
    const snap = 1e-10;
    const key = (p) => Math.round(p[u] / snap) + "," + Math.round(p[v] / snap);
    for (let i = 0; i < indices.length; i += 3) {
        const owner = owners[faceIndices[i / 3]];
        let part = byOwner.get(owner);
        if (!part) {
            part = { low: Infinity, high: -Infinity, edges: new Map() };
            byOwner.set(owner, part);
        }
        const first = vertices[indices[i]],
            second = vertices[indices[i + 1]],
            third = vertices[indices[i + 2]];
        const low = Math.min(first[axis], second[axis], third[axis]),
            high = Math.max(first[axis], second[axis], third[axis]);
        part.low = Math.min(part.low, low);
        part.high = Math.max(part.high, high);
        if (low >= at || high < at) continue;
        const hits = [];
        for (let j = 0; j < 3; j++) {
            const a = vertices[indices[i + j]],
                b = vertices[indices[i + ((j + 1) % 3)]];
            if ((a[axis] < at) === (b[axis] < at)) continue;
            const t = (at - a[axis]) / (b[axis] - a[axis]);
            const p = a.map((n, k) => n + t * (b[k] - n));
            p[axis] = at;
            hits.push(p);
        }
        if (hits.length !== 2) continue;
        const [a, b] = hits.map(key);
        if (a === b) continue;
        const segmentKey = a < b ? a + ";" + b : b + ";" + a;
        // A plane touching an edge from just one side emits the edge twice.
        if (part.edges.has(segmentKey)) part.edges.delete(segmentKey);
        else part.edges.set(segmentKey, hits);
    }
    const sections = new Map();
    for (const [owner, part] of byOwner) {
        if (part.low >= at || part.high <= at || !part.edges.size) continue;
        const segments = [...part.edges.values()];
        const events = new Map();
        function event(y) {
            const k = Math.round(y / snap);
            if (!events.has(k)) events.set(k, { y, begin: [], end: [] });
            return events.get(k);
        }
        for (const segment of segments) {
            const [a, b] = segment[0][v] <= segment[1][v] ? segment : [segment[1], segment[0]];
            const low = event(a[v]),
                high = event(b[v]);
            if (low === high) continue;
            const edge = { a, slope: (b[u] - a[u]) / (b[v] - a[v]) };
            low.begin.push(edge);
            high.end.push(edge);
        }
        const rows = [...events.values()].sort((a, b) => a.y - b.y);
        const active = new Set(),
            triangles = [];
        const xAt = (edge, y) => edge.a[u] + (y - edge.a[v]) * edge.slope;
        const position = (x, y) => {
            const p = [0, 0, 0];
            p[axis] = at;
            p[u] = x;
            p[v] = y;
            return p;
        };
        let closed = true;
        for (let i = 0; i + 1 < rows.length; i++) {
            const row = rows[i],
                y0 = row.y,
                y1 = rows[i + 1].y;
            for (const e of row.end) active.delete(e);
            for (const e of row.begin) active.add(e);
            const mid = (y0 + y1) / 2;
            const crossing = [...active].sort((a, b) => xAt(a, mid) - xAt(b, mid));
            if (crossing.length % 2) {
                closed = false;
                break;
            }
            for (let j = 0; j < crossing.length; j += 2) {
                const a = crossing[j],
                    b = crossing[j + 1];
                if (xAt(b, mid) - xAt(a, mid) <= snap) continue;
                const loLeft = position(xAt(a, y0), y0),
                    loRight = position(xAt(b, y0), y0);
                const hiLeft = position(xAt(a, y1), y1),
                    hiRight = position(xAt(b, y1), y1);
                if (loRight[u] - loLeft[u] > snap) triangles.push(loLeft, loRight, hiRight);
                if (hiRight[u] - hiLeft[u] > snap) triangles.push(loLeft, hiRight, hiLeft);
            }
        }
        sections.set(owner, { segments, triangles: closed ? triangles : [], closed });
    }
    return { axis, at, u, v, sections };
}

function viewerSectionContains(section, owner, point) {
    const part = section.sections.get(owner);
    if (!part?.closed) return false;
    const { u, v } = section;
    let inside = false;
    for (const [a, b] of part.segments) {
        if ((a[v] > point[v]) === (b[v] > point[v])) continue;
        const x = a[u] + ((point[v] - a[v]) / (b[v] - a[v])) * (b[u] - a[u]);
        if (x > point[u]) inside = !inside;
    }
    return inside;
}

function clipViewerSectionLine(a, b, axis, at, sign) {
    const sa = sign * (a[axis] - at),
        sb = sign * (b[axis] - at);
    if (sa > 0 && sb > 0) return null;
    if (sa <= 0 && sb <= 0) return [a, b];
    const p = a.map((n, k) => n + (sa / (sa - sb)) * (b[k] - n));
    return sa > 0 ? [p, b] : [a, p];
}
