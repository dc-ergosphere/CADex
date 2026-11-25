/* Principal-plane sections in normalized model coordinates. A cross-section belongs
 * to the material present on both sides of the plane, independently per occurrence. */
function buildViewerSection(vertices, indices, faceIndices, owners, axis, at) {
    const u = (axis + 1) % 3,
        v = (axis + 2) % 3;
    const snap = 1e-10;
    const below = 1,
        above = 2,
        both = below | above;
    const sides = new Int8Array(vertices.length);
    for (let i = 0; i < vertices.length; i++) {
        const d = vertices[i][axis] - at;
        sides[i] = d < -snap ? -1 : d > snap ? 1 : 0;
    }
    const byOwner = new Map();
    const point = (x, y) => {
        const p = [0, 0, 0];
        p[axis] = at;
        p[u] = x;
        p[v] = y;
        return p;
    };
    for (let i = 0; i < indices.length; i += 3) {
        const ia = indices[i],
            ib = indices[i + 1],
            ic = indices[i + 2];
        const lo = Math.min(sides[ia], sides[ib], sides[ic]);
        const hi = Math.max(sides[ia], sides[ib], sides[ic]);
        if (lo === hi) continue;
        const mask = (lo < 0 ? below : 0) | (hi > 0 ? above : 0);
        const hits = [];
        for (let j = 0; j < 3; j++) {
            const a = indices[i + j],
                b = indices[i + ((j + 1) % 3)];
            if (!sides[a]) hits.push(vertices[a]);
            else if (sides[a] * sides[b] < 0) {
                const p = vertices[a],
                    q = vertices[b];
                const t = (at - p[axis]) / (q[axis] - p[axis]);
                hits.push(point(p[u] + t * (q[u] - p[u]), p[v] + t * (q[v] - p[v])));
            }
        }
        if (hits.length !== 2) continue;
        const [a, b] = hits.map((p) => [Math.round(p[u] / snap), Math.round(p[v] / snap)]);
        if (a[0] === b[0] && a[1] === b[1]) continue;
        const owner = owners[faceIndices[i / 3]];
        let edges = byOwner.get(owner);
        if (!edges) byOwner.set(owner, (edges = new Map()));
        const key = a[0] < b[0] || (a[0] === b[0] && a[1] < b[1]) ? a + ";" + b : b + ";" + a;
        const previous = edges.get(key);
        if (previous) {
            previous.mask ^= mask;
            if (!previous.mask) edges.delete(key);
        } else edges.set(key, { a, b, mask });
    }
    const sections = new Map();
    for (const [owner, edges] of byOwner) {
        let masks = 0;
        for (const edge of edges.values()) masks |= edge.mask;
        if (masks !== both) continue;
        const events = new Map();
        function event(y) {
            if (!events.has(y)) events.set(y, { y, begin: [], end: [] });
            return events.get(y);
        }
        const segments = [],
            triangles = [];
        const mixed = [...edges.values()].some((e) => e.mask !== both);
        const position = (x, y) => point(x * snap, y * snap);
        for (const edge of edges.values()) {
            let { a, b } = edge;
            if (!mixed) segments.push([position(...a), position(...b)]);
            if (a[1] === b[1]) continue;
            if (a[1] > b[1]) [a, b] = [b, a];
            const line = { x: a[0], y: a[1], slope: (b[0] - a[0]) / (b[1] - a[1]), mask: edge.mask };
            event(a[1]).begin.push(line);
            event(b[1]).end.push(line);
        }
        const xAt = (e, y) => e.x + (y - e.y) * e.slope;
        const rows = [...events.values()].sort((a, b) => a.y - b.y);
        const active = new Set();
        let previousTop = [],
            sideRuns = new Map(),
            closed = true;
        // At a horizontal event only the symmetric difference between adjoining
        // filled intervals is an outline. This also handles unequal subdivisions.
        function horizontal(y, bottom) {
            const ends = previousTop.concat(bottom).sort((a, b) => a - b);
            for (let i = 0; i + 1 < ends.length; i += 2) {
                if (ends[i + 1] - ends[i] > 1) segments.push([position(ends[i], y), position(ends[i + 1], y)]);
            }
        }
        function slab(y0, y1) {
            const mid = (y0 + y1) / 2;
            const crossing = [...active].sort((a, b) => xAt(a, mid) - xAt(b, mid));
            // Boundaries of opposite one-sided traces can intersect between
            // rows. Split at their intersection before ordering the intervals.
            for (let i = 1; i < crossing.length; i++) {
                const l = crossing[i - 1],
                    r = crossing[i];
                const low = xAt(r, y0) - xAt(l, y0),
                    high = xAt(r, y1) - xAt(l, y1);
                if (low < -1 || high < -1) {
                    const y = y0 + ((y1 - y0) * low) / (low - high);
                    if (y > y0 && y < y1) return y;
                }
            }
            let parity = 0,
                left = null;
            const bottom = [],
                top = [],
                nextRuns = new Map();
            function side(edge, a, b) {
                const run = sideRuns.get(edge);
                if (run) run[1] = b;
                else segments.push([a, b]);
                nextRuns.set(edge, run || segments[segments.length - 1]);
            }
            for (let i = 0; i < crossing.length; ) {
                const edge = crossing[i++],
                    startX = xAt(edge, mid),
                    before = parity;
                parity ^= edge.mask;
                while (i < crossing.length && Math.abs(xAt(crossing[i], mid) - startX) < 1)
                    parity ^= crossing[i++].mask;
                if (before !== both && parity === both) left = edge;
                else if (before === both && parity !== both) {
                    const lx = xAt(left, y0),
                        rx = xAt(edge, y0),
                        lt = xAt(left, y1),
                        rt = xAt(edge, y1);
                    const a = position(lx, y0),
                        b = position(rx, y0),
                        c = position(rt, y1),
                        d = position(lt, y1);
                    if (rx - lx > 1) triangles.push(a, b, c);
                    if (rt - lt > 1) triangles.push(a, c, d);
                    if (mixed) {
                        if (rx - lx > 1) bottom.push(lx, rx);
                        if (rt - lt > 1) top.push(lt, rt);
                        side(left, a, d);
                        side(edge, b, c);
                    }
                }
            }
            if (parity !== 0) closed = false;
            if (mixed) {
                horizontal(y0, bottom);
                previousTop = top;
                sideRuns = nextRuns;
            }
        }
        for (let i = 0; i + 1 < rows.length && closed; i++) {
            for (const e of rows[i].end) active.delete(e);
            for (const e of rows[i].begin) active.add(e);
            const pending = [[rows[i].y, rows[i + 1].y]];
            while (pending.length && closed) {
                const [y0, y1] = pending.pop();
                const split = slab(y0, y1);
                if (split !== undefined) pending.push([split, y1], [y0, split]);
            }
        }
        if (!closed) {
            sections.set(owner, {
                segments: [...edges.values()].map((e) => [position(...e.a), position(...e.b)]),
                triangles: [],
                closed,
            });
        } else if (triangles.length) {
            if (mixed) horizontal(rows[rows.length - 1].y, []);
            sections.set(owner, { segments, triangles, closed });
        }
    }
    return { axis, at, u, v, sections };
}

function viewerSectionContains(section, owner, point) {
    const part = section.sections.get(owner);
    if (!part?.closed) return false;
    const { u, v } = section;
    let inside = false;
    for (const [a, b] of part.segments) {
        const aboveA = a[v] > point[v],
            aboveB = b[v] > point[v];
        if (aboveA === aboveB) continue;
        const x = a[u] + ((point[v] - a[v]) / (b[v] - a[v])) * (b[u] - a[u]);
        if (x > point[u]) inside = !inside;
    }
    return inside;
}

function clipViewerSectionLine(a, b, axis, at, sign) {
    const side = (p) => (Math.abs(p[axis] - at) <= 1e-10 ? 0 : sign * (p[axis] - at));
    const sa = side(a),
        sb = side(b);
    if (sa > 0 && sb > 0) return null;
    if (sa <= 0 && sb <= 0) return [a, b];
    const p = a.map((n, k) => n + (sa / (sa - sb)) * (b[k] - n));
    return sa > 0 ? [p, b] : [a, p];
}
