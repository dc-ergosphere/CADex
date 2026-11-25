const canvas = document.querySelector("canvas");
const context = canvas.getContext("2d");
const size = [0, 1, 2].map(i => data.bounds[i+3] - data.bounds[i]);
const center = size.map((s, i) => data.bounds[i] + s/2);
const vertices = data.vertices.map(p => p.map((v, i) => v - center[i]));
const colors = [[135,164,177], [178,187,191], [120,153,159], [174,154,124]];
const parts = [...new Set(data.faces.map(f => f.part))];
const faceColors = data.faces.map(f => colors[parts.indexOf(f.part) % colors.length]);
document.querySelector("output").textContent = size.map(n => Number(n.toFixed(3))).join(" × ") + " mm";

let yaw = .56, pitch = .48, zoom = 1;
let drag, down, selection, frame, buffer, depths, hits, projected;

function schedule() {
    if (!frame) frame = requestAnimationFrame(draw);
}

function draw() {
    frame = 0;
    const ratio = Math.min(devicePixelRatio || 1, 2);
    const width = Math.round(canvas.clientWidth * ratio);
    const height = Math.round(canvas.clientHeight * ratio);
    if (!buffer || width !== canvas.width || height !== canvas.height) {
        canvas.width = width;
        canvas.height = height;
        buffer = context.createImageData(width, height);
        depths = new Float64Array(width * height);
        hits = new Int32Array(width * height);
    }
    buffer.data.fill(0);
    depths.fill(-Infinity);
    hits.fill(-1);
    const c = Math.cos(yaw), s = Math.sin(yaw), v = Math.cos(pitch), u = Math.sin(pitch);
    const scale = .80 * Math.min(width, height) * zoom / Math.hypot(...size);
    projected = vertices.map(([x,y,z]) => [
        width/2 + scale * (c*x+s*y),
        height/2 - scale * (v*z + u*(-s*x+c*y)),
        v*(s*x-c*y) + u*z
    ]);
    for (let i = 0; i < data.indices.length; i += 3) {
        const a = projected[data.indices[i]], b = projected[data.indices[i+1]], d = projected[data.indices[i+2]];
        const bx = b[0]-a[0], by = b[1]-a[1], dx = d[0]-a[0], dy = d[1]-a[1];
        const area = bx*dy - by*dx;
        if (area >= -1e-12) continue;
        const left = Math.max(0, Math.floor(Math.min(a[0],b[0],d[0])));
        const right = Math.min(width-1, Math.ceil(Math.max(a[0],b[0],d[0])));
        const top = Math.max(0, Math.floor(Math.min(a[1],b[1],d[1])));
        const bottom = Math.min(height-1, Math.ceil(Math.max(a[1],b[1],d[1])));
        const db = b[2]-a[2], dd = d[2]-a[2];
        const nx = -(by*dd-db*dy)*scale, ny = -(db*dx-bx*dd)*scale, nz = -area;
        const light = .47+.53*Math.max(0,(-.35*nx-.69*ny+.63*nz)/Math.hypot(nx,ny,nz));
        const face = data.faceIndices[i/3];
        const rgb = selection?.face === face ? [238,159,67] : faceColors[face];
        const r = rgb[0]*light, g = rgb[1]*light, blue = rgb[2]*light;
        for (let y = top; y <= bottom; y++) {
            let p = y*width + left;
            for (let x = left; x <= right; x++, p++) {
                const x0 = x+.5-a[0], y0 = y+.5-a[1];
                const wb = (x0*dy-y0*dx)/area, wd = (bx*y0-by*x0)/area;
                if (wb < -1e-9 || wd < -1e-9 || wb+wd > 1+1e-9) continue;
                const depth = a[2]+wb*db+wd*dd;
                if (depth <= depths[p]) continue;
                depths[p] = depth;
                hits[p] = i;
                const offset = p*4;
                buffer.data[offset] = r;
                buffer.data[offset+1] = g;
                buffer.data[offset+2] = blue;
                buffer.data[offset+3] = 255;
            }
        }
    }
    context.putImageData(buffer, 0, 0);
}

function pick(event) {
    if (frame) {cancelAnimationFrame(frame); draw();}
    const x = Math.floor(event.offsetX * canvas.width / canvas.clientWidth);
    const y = Math.floor(event.offsetY * canvas.height / canvas.clientHeight);
    const i = hits[y*canvas.width+x];
    selection = null;
    if (i >= 0) {
        const ids = data.indices.slice(i,i+3);
        const [a,b,c] = ids.map(index => projected[index]);
        const px = x+.5-a[0], py = y+.5-a[1], bx = b[0]-a[0], by = b[1]-a[1], cx = c[0]-a[0], cy = c[1]-a[1];
        const area = bx*cy-by*cx, u = (px*cy-py*cx)/area, v = (bx*py-by*px)/area;
        const point = [0,1,2].map(k => Number(((1-u-v)*data.vertices[ids[0]][k]+u*data.vertices[ids[1]][k]+v*data.vertices[ids[2]][k]).toFixed(4)));
        const face = data.faceIndices[i/3];
        const record = {...data.faces[face],point_mm:point};
        selection = {face,record};
        document.querySelector("#occurrence").textContent = record.occurrence + " · " + record.part;
        document.querySelector("#coords").textContent = point.join(", ") + " mm";
        document.querySelector("#copy").textContent = "Copy selection";
    }
    document.querySelector("aside").hidden = !selection;
    if (data.revision) fetch("/selection", {
        method: "POST", headers: {"Content-Type":"application/json"},
        body: JSON.stringify({revision:data.revision,selection:selection?.record ?? null})
    }).catch(() => {});
    schedule();
}

document.querySelector("#copy").onclick = async () => {
    if (!selection) return;
    const value = JSON.stringify(selection.record);
    try {
        await navigator.clipboard.writeText(value);
        document.querySelector("#copy").textContent = "Copied";
    } catch { window.prompt("Copy selection", value); }
};
canvas.onpointerdown = e => {
    down = drag = [e.clientX,e.clientY];
    canvas.setPointerCapture(e.pointerId);
};
canvas.onpointermove = e => {
    if (!drag) return;
    yaw += (e.clientX-drag[0])*.009;
    pitch = Math.min(Math.PI/2, Math.max(-Math.PI/2, pitch+(e.clientY-drag[1])*.009));
    drag = [e.clientX,e.clientY];
    document.querySelector("select").selectedIndex = -1;
    schedule();
};
canvas.onpointerup = e => {
    if (down && Math.hypot(e.clientX-down[0],e.clientY-down[1]) < 3) pick(e);
    down = drag = null;
};
canvas.onpointercancel = () => down = drag = null;
canvas.onwheel = e => {
    e.preventDefault();
    zoom = Math.max(.08, Math.min(32, zoom*Math.exp(-e.deltaY*.001)));
    schedule();
};
document.querySelector("select").onchange = e => {
    [yaw,pitch] = [[.56,.48],[0,Math.PI/2],[0,0],[Math.PI/2,0]][e.target.selectedIndex];
    schedule();
};
document.querySelector("#fit").onclick = () => { zoom=1; schedule(); };
window.onresize = schedule;
if (data.revision) {
    const restore = sessionStorage.getItem("cadexOrientation");
    if (restore) {
        [yaw,pitch,zoom] = JSON.parse(restore);
        sessionStorage.removeItem("cadexOrientation");
    }
    const hint = document.querySelector("footer span");
    const initialHint = hint.textContent;
    async function refresh() {
        try {
            const state = await (await fetch("/status", {cache:"no-store"})).json();
            if (state.revision !== data.revision) {
                sessionStorage.setItem("cadexOrientation", JSON.stringify([yaw,pitch,zoom]));
                location.reload();
                return;
            }
            hint.textContent = state.error || initialHint;
        } catch {hint.textContent = "Viewer disconnected. Retrying…";}
        setTimeout(refresh, 800);
    }
    setTimeout(refresh, 800);
}
schedule();
