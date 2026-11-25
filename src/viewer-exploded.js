/* Drawing presentation transforms are translations in the scene's installed world axes. */
let activePreset = null,
    separation = 100;
const balloonNodes = [];
function displayPoint(p, path) {
    const delta = activePreset && occurrences.get(path)?.delta;
    return delta ? p.map((x, i) => x + delta[i]) : p;
}
function pointText(p, path) {
    const text = p.join(", ") + " mm";
    return activePreset && occurrences.get(path)?.delta.some((x) => x !== 0)
        ? "Installed " + text + " · Display " + displayPoint(p, path).map(formatViewerMillimetres).join(", ") + " mm"
        : text;
}
function presentationColor(o) {
    return activePreset && selected?.record.occurrence === o.path ? amber : o.color;
}
function displayDrawing(row) {
    if (!activePreset || !row.owners.length) return row;
    const owner = row.owners[0],
        delta = occurrences.get(owner).delta;
    if (row.owners.some((p) => occurrences.get(p).delta.some((x, i) => Math.abs(x - delta[i]) > 1e-9))) return null;
    return {
        ...row,
        labelPoint: displayPoint(row.labelPoint, owner),
        anchors: row.anchors.map((p) => displayPoint(p, owner)),
        lines: row.lines.map((line) => line.map((p) => displayPoint(p, owner))),
    };
}
function displayMeasurement(row) {
    if (!activePreset || !row.owners.length) return row;
    const [first, last = first] = row.owners;
    let start = displayPoint(row.start, first);
    const end = displayPoint(row.end, last);
    const same = occurrences.get(first).delta.every((v, k) => Math.abs(v - occurrences.get(last).delta[k]) < 1e-9);
    if (same) return { ...row, start, end };
    const delta = sub(end, start);
    const span = row.normal ? dot(row.normal, delta) : Math.hypot(...delta);
    if (row.normal) start = end.map((v, k) => v - row.normal[k] * span);
    return { ...row, start, end, label: "Installed " + row.label + " · Display " + mm(Math.abs(span)) };
}
function chooseBalloon(b) {
    const o = occurrences.get(b.path);
    if (!o?.visible || (cut && cutSide(local(displayPoint(b.installed_mm, b.path))) > 1e-8)) return;
    const face = data.faces.findIndex((f) => f.occurrence === b.path && f.face_index === b.face_index);
    if (face < 0) return;
    setMeasureMode("off");
    select({
        face,
        point: b.installed_mm,
        record: { occurrence: b.path, part: b.part, face_index: b.face_index, point_mm: b.installed_mm },
    });
}
function buildBalloonNodes() {
    const overlay = el("explode-overlay"),
        list = el("explode-items");
    overlay.replaceChildren();
    list.replaceChildren();
    balloonNodes.length = 0;
    const notes = el("explode-notes");
    notes.replaceChildren(
        ...(activePreset?.notes ?? []).map((note) => {
            const li = document.createElement("li");
            li.textContent = note;
            return li;
        }),
    );
    notes.hidden = !notes.children.length;
    const svg = (tag) => document.createElementNS("http://www.w3.org/2000/svg", tag);
    for (const balloon of activePreset?.balloons ?? []) {
        const group = svg("g"),
            line = svg("line"),
            circle = svg("circle"),
            text = svg("text"),
            title = svg("title");
        const name = "Item " + balloon.item + " · " + balloon.path;
        title.textContent = name;
        circle.setAttribute("r", Math.max(11, 6 + 4 * String(balloon.item).length));
        text.textContent = String(balloon.item);
        group.setAttribute("role", "button");
        group.setAttribute("tabindex", "0");
        group.setAttribute("aria-label", name);
        group.dataset.occurrence = balloon.path;
        group.append(title, line, circle, text);
        overlay.append(group);
        const button = document.createElement("button");
        button.type = "button";
        button.textContent = name;
        button.dataset.occurrence = balloon.path;
        list.append(button);
        group.onclick = button.onclick = () => chooseBalloon(balloon);
        group.onkeydown = (e) => {
            if (e.key === "Enter" || e.key === " ") {
                e.preventDefault();
                chooseBalloon(balloon);
            }
        };
        balloonNodes.push({ balloon, group, line, circle, text, button });
    }
}
function drawExplodedBalloons(camera) {
    if (!balloonNodes.length) return;
    const overlay = el("explode-overlay"),
        w = canvas.clientWidth,
        h = canvas.clientHeight,
        placed = [];
    overlay.setAttribute("viewBox", `0 0 ${w} ${h}`);
    for (const { balloon: b, group, line, circle, text, button } of balloonNodes) {
        const anchor = local(displayPoint(b.installed_mm, b.path)),
            screen = project(anchor, camera);
        const visible = occurrences.get(b.path).visible && (!cut || cutSide(anchor) <= 1e-8);
        const sx = (screen[0] * w) / canvas.width,
            sy = (screen[1] * h) / canvas.height;
        const shown = visible && screen[2] > 0 && sx >= 0 && sx <= w && sy >= 0 && sy <= h;
        group.style.display = shown ? "" : "none";
        button.disabled = !visible;
        const active = String(selected?.record.occurrence === b.path);
        group.setAttribute("aria-pressed", active);
        button.setAttribute("aria-pressed", active);
        if (!shown) continue;
        const pad = Number(circle.getAttribute("r")) + 3;
        const x = clamp(sx + 2 * b.offset_mm[0], pad, w - pad);
        let y = clamp(sy + 2 * b.offset_mm[1], pad, h - pad);
        // Keep crowded labels independently reachable at the current viewport size.
        for (
            let step = 0;
            step < placed.length + 1 && placed.some((p) => Math.hypot(p[0] - x, p[1] - y) < pad + p[2] - 3);
            step++
        )
            y = y + 2 * pad < h - pad ? y + 2 * pad : pad;
        placed.push([x, y, pad]);
        for (const [k, v] of [
            ["x1", sx],
            ["y1", sy],
            ["x2", x],
            ["y2", y],
        ])
            line.setAttribute(k, v);
        circle.setAttribute("cx", x);
        circle.setAttribute("cy", y);
        text.setAttribute("x", x);
        text.setAttribute("y", y);
    }
}
function setExploded(preset, percent, frame = true) {
    const previous = activePreset;
    activePreset = preset;
    separation = clamp(percent, 0, 100);
    const bounds = newBounds();
    displayRadius = 1;
    for (const o of occurrences.values()) {
        const native = nativeOccurrences.get(o.path);
        const delta = (preset?.offsets[o.path] ?? [0, 0, 0]).map((x) => (x * separation) / 100);
        if (delta.some((x, k) => x !== o.delta[k])) {
            o.delta = delta;
            const shift = delta.map((x) => x / radius);
            const move = (p) => p.map((x, k) => x + shift[k]);
            const [start, end] = native.mesh_range;
            for (let i = start; i < end; i++) vertices[i] = move(installedVertices[i]);
            o.curves = o.installedCurves.map((curve) => curve.map(move));
            o.bounds = o.installedBounds.map((x, k) => x + shift[k % 3]);
        }
        if (native) {
            const b = native.bounds_mm.map((x, k) => x + delta[k % 3]);
            addToBounds(bounds, b.slice(0, 3));
            addToBounds(bounds, b.slice(3));
        }
        displayRadius = Math.max(displayRadius, 1 + Math.hypot(...delta) / radius);
    }
    displayBounds = preset ? bounds : data.bounds;
    const cutAt = cut ? { axis: cut.axis, at: center[cut.axis] + cut.at * radius } : null;
    cut = null;
    if (previous !== preset) buildBalloonNodes();
    el("explode-preset").value = preset ? String(data.explodedViews.indexOf(preset)) : "";
    el("explode-open").setAttribute("aria-pressed", String(Boolean(preset)));
    el("explode-open").title = preset ? preset.number + " · " + Number(separation.toFixed(2)) + "%" : "Assembly views";
    el("explode-scale-field").hidden = !preset || !Object.keys(preset.offsets).length;
    el("explode-scale").value = String(separation);
    el("explode-percent").value = Number(separation.toFixed(2)) + "%";
    el("explode-link").disabled = !preset;
    el("explode-isolate").hidden = !preset?.scope;
    el("dimension-overall").parentNode.lastChild.textContent = preset ? " Displayed X, Y, Z" : " Overall X, Y, Z";
    if (selected) el("coords").textContent = pointText(selected.record.point_mm, selected.record.occurrence);
    updateDimensionBounds();
    updateDrawingChoices();
    renderMeasurements();
    if (cutAt) setCut(cutAt.axis, cutAt.at);
    if (frame) fit();
    else schedule();
}
function findExploded(id, scope) {
    const matches = (data.explodedViews ?? []).filter((v) => v.drawing === id && (scope === null || v.scope === scope));
    return matches.length === 1 ? matches[0] : null;
}
function restoreExploded(state) {
    if (!state) return;
    const p = findExploded(state.drawing, state.scope);
    if (p && Number.isFinite(state.percent)) setExploded(p, state.percent, false);
    else {
        el("explode-open").hidden = false;
        el("explode-warnings").textContent =
            "The saved drawing view is unavailable in this revision. Showing the assembled model.";
    }
}
function applyExplodeLink(previous) {
    const params = new URLSearchParams(location.hash.slice(1));
    if (!params.has("explode")) {
        if (previous?.has("explode")) setExploded(null, 100);
        return;
    }
    const p = findExploded(params.get("explode"), params.get("scope"));
    const percent = params.has("separation") ? Number(params.get("separation")) : 100;
    if (p && Number.isFinite(percent) && percent >= 0 && percent <= 100) setExploded(p, percent);
    else {
        setExploded(null, 100);
        el("explode-open").hidden = false;
        el("explode-warnings").textContent = "The linked view or separation is unavailable.";
        setPanelVisibility("explode", true);
    }
}
function writeExplodeFragment(params) {
    for (const key of ["explode", "scope", "separation"]) params.delete(key);
    if (!activePreset) return;
    params.set("explode", activePreset.drawing);
    if (activePreset.scope) params.set("scope", activePreset.scope);
    params.set("separation", String(separation));
}
function configureExploded() {
    const views = data.explodedViews ?? [],
        warnings = data.explodedWarnings ?? [],
        menu = el("explode-preset");
    el("explode-open").hidden = !views.length && !warnings.length;
    menu.append(option("Assembled", ""));
    for (const [i, p] of views.entries())
        menu.append(option(p.number + " · " + p.title + (p.scope ? " · " + p.scope : ""), String(i)));
    el("explode-warnings").textContent = warnings.join(" · ");
    el("explode-open").onclick = () => setPanelVisibility("explode", el("explode-panel").hidden);
    el("explode-close").onclick = () => setPanelVisibility("explode", false);
    el("explode-scale-field").hidden = true;
    el("explode-link").disabled = true;
    menu.onchange = () => setExploded(menu.value === "" ? null : views[Number(menu.value)], 100);
    el("explode-isolate").onclick = () => {
        if (!activePreset?.scope) return;
        for (const o of occurrences.values())
            o.visible = o.path === activePreset.scope || o.path.startsWith(activePreset.scope + "/");
        syncVisibility();
        fit();
    };
    el("explode-scale").oninput = () => setExploded(activePreset, el("explode-scale").valueAsNumber);
    el("explode-link").onclick = async () => {
        const url = new URL(location.href),
            params = new URLSearchParams(url.hash.slice(1));
        writeExplodeFragment(params);
        if (cut)
            params.set(
                "section",
                [["x", "y", "z"][cut.axis], el("section-position").value, cutSign() < 0 ? "higher" : "lower"].join(","),
            );
        else params.delete("section");
        url.hash = params.toString();
        try {
            await navigator.clipboard.writeText(url.href);
        } catch {
            window.prompt("Copy view link", url.href);
        }
    };
}
