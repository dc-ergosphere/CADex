// Rust supplies joint frames in the authored world pose, ordered from parent to child.
const motionIdentity = [1,0,0,0, 0,1,0,0, 0,0,1,0, 0,0,0,1];
const motionInputs = new Map();
const motionTrackLeaves = new Map();
let motionActive = false;
function motionProduct(a,b) {
    const m = motionIdentity.slice();
    for (let i=0;i<3;i++) for (let j=0;j<4;j++) {
        m[4*i+j] = a[4*i]*b[j] + a[4*i+1]*b[4+j] + a[4*i+2]*b[8+j] + (j===3 ? a[4*i+3] : 0);
    }
    return m;
}
function motionPoint(m,p,translate=true) {
    return [0,4,8].map(i=>m[i]*p[0]+m[i+1]*p[1]+m[i+2]*p[2]+(translate ? m[i+3] : 0));
}
function jointDelta(j,q) {
    const [x,y,z] = j.axis;
    if (j.kind === "slider") return [1,0,0,x*q, 0,1,0,y*q, 0,0,1,z*q, 0,0,0,1];
    const angle = (q % 360)*Math.PI/180, c=Math.cos(angle), s=Math.sin(angle), t=1-c;
    const m=[c+t*x*x,t*x*y-s*z,t*x*z+s*y,0, t*y*x+s*z,c+t*y*y,t*y*z-s*x,0,
             t*z*x-s*y,t*z*y+s*x,c+t*z*z,0, 0,0,0,1];
    const rotated = motionPoint(m,j.origin,false);
    for (let i=0;i<3;i++) m[4*i+3]=j.origin[i]-rotated[i];
    return m;
}
function motionPoses() {
    return Object.fromEntries(Object.entries(data.motion.rest).map(([path,rest]) => {
        const delta=occurrences.get(path)?.motion;
        return [path,delta ? motionProduct(delta,rest) : rest];
    }));
}
// A track is an absolute rigid delta from the installed world pose. Its first
// three components move the pivot, and its quaternion is ordered x,y,z,w.
function sampledTrackDelta(track, index, fraction) {
    const a = track.poses[index], b = track.poses[index+1];
    const qa = a.slice(3), qb = b.slice(3);
    let dot = qa.reduce((sum, value, k) => sum + value*qb[k], 0);
    if (dot < 0) {
        for (let k=0; k<4; k++) qb[k] = -qb[k];
        dot = -dot;
    }
    let wa = 1-fraction, wb = fraction;
    if (dot < 0.9995) {
        const angle = Math.acos(Math.min(1,dot)), sin = Math.sin(angle);
        wa = Math.sin((1-fraction)*angle)/sin;
        wb = Math.sin(fraction*angle)/sin;
    }
    const q = qa.map((v,k) => wa*v+wb*qb[k]);
    const length = Math.hypot(...q);
    const [x,y,z,w] = q.map(v=>v/length);
    const delta = [
        1-2*(y*y+z*z), 2*(x*y-w*z), 2*(x*z+w*y), 0,
        2*(x*y+w*z), 1-2*(x*x+z*z), 2*(y*z-w*x), 0,
        2*(x*z-w*y), 2*(y*z+w*x), 1-2*(x*x+y*y), 0,
        0,0,0,1
    ];
    const rotated = motionPoint(delta,track.pivot,false);
    for (let k=0; k<3; k++) {
        delta[4*k+3] = track.pivot[k] - rotated[k] + a[k] + fraction*(b[k]-a[k]);
    }
    return delta;
}
function applySampledTracks(transforms) {
    const table = data.motion.tracks;
    if (!table) return;
    const input = motionInputs.get(table.control);
    if (input.value === input.control.value) return;
    const p = table.positions;
    let lo = 0, hi = p.length-1;
    while (hi-lo > 1) {
        const mid = Math.floor((lo+hi)/2);
        if (input.value < p[mid]) hi=mid; else lo=mid;
    }
    const fraction = (input.value-p[lo])/(p[hi]-p[lo]);
    for (const track of table.tracks) {
        const delta = sampledTrackDelta(track,lo,fraction);
        for (const path of motionTrackLeaves.get(track.path)) transforms.set(path,delta);
    }
}
function poseGeometry() {
    const transforms = new Map();
    for (const joint of data.motion.joints) {
        let q=0;
        for (const term of joint.terms) {
            const input=motionInputs.get(term.control);
            q+=term.scale*(input.value-input.control.value);
        }
        if (q===0) continue;
        const delta=jointDelta(joint,q);
        for (const path of joint.leaves) transforms.set(path,motionProduct(transforms.get(path) ?? motionIdentity,delta));
    }
    applySampledTracks(transforms);
    const bounds=newBounds();
    for (const o of occurrences.values()) {
        const delta=transforms.get(o.path);
        if (o.motion || delta) {
            o.motion=delta;
            const [first,last]=nativeOccurrences.get(o.path).mesh_range;
            o.bounds=delta ? newBounds() : o.installedBounds;
            // The GPU and CPU both consume this rigid transform in centred scene units.
            const norm=delta?.slice();
            if (norm) motionPoint(delta,center).forEach((v,k)=>norm[4*k+3]=(v-center[k])/radius);
            o.motionLocal=norm;
            for (let i=first;i<last;i++) {
                vertices[i]=norm ? motionPoint(norm,installedVertices[i]) : installedVertices[i];
                if (norm) addToBounds(o.bounds,vertices[i]);
            }
            o.curves=norm ? o.installedCurves.map(curve=>curve.map(p=>motionPoint(norm,p))) : o.installedCurves;
        }
        addToBounds(bounds,o.bounds.slice(0,3)); addToBounds(bounds,o.bounds.slice(3));
    }
    displayBounds=motionActive ? bounds.map((v,k)=>v*radius+center[k%3]) : data.bounds;
    displayRadius=motionActive ? Math.hypot(...[0,1,2].map(k=>Math.max(Math.abs(bounds[k]),Math.abs(bounds[k+3])))) : 1;
}
function setMotionInputs() {
    if (activePreset) setExploded(null,100,false);
    motionActive=Array.from(motionInputs.values()).some(i=>i.value!==i.control.value);
    const plane=cut && {axis:cut.axis,mm:cut.at*radius+center[cut.axis]};
    poseGeometry();
    if (motionActive && measureMode()!=="off") setMeasureMode("off");
    el("motion-open").setAttribute("aria-pressed",String(motionActive));
    el("motion-reset").disabled=!motionActive;
    el("dimensions-open").disabled=el("explode-open").disabled=el("section-link").disabled=motionActive;
    el("dimension-overlay").toggleAttribute("hidden",motionActive);
    el("motion-status").textContent=motionActive ? "Restore the authored pose for drawing dimensions, measurements and shared views." : "";
    updateDimensionBounds();
    if (selected) el("coords").textContent=pointText(selected.record.point_mm,selected.record.occurrence);
    if (plane) { cut=null; setCut(plane.axis,plane.mm); }
    schedule();
}
function resetMotion() {
    for (const input of motionInputs.values()) {
        syncMotionDriver(input, input.control.value);
    }
    setMotionInputs();
}
function syncMotionDriver(state, value, editing) {
    state.value = value;
    for (const input of [state.number, state.slider]) {
        if (input !== editing) input.value = String(value);
    }
    for (const {input, mmPerTurn} of state.rotations) {
        input.value = String((value - state.control.value) / mmPerTurn);
    }
}
function addTurnControls(row, state) {
    const {control} = state;
    if (control.unit !== "mm") return;
    for (const joint of data.motion.joints) {
        if (joint.kind !== "revolute" || joint.terms.length !== 1) continue;
        const {control: driver, scale: degreesPerMm} = joint.terms[0];
        if (driver !== control.id || !degreesPerMm || !Number.isFinite(degreesPerMm)) continue;
        const mmPerTurn = 360 / degreesPerMm;
        const turnsAtMin = (control.min - control.value) / mmPerTurn;
        const turnsAtMax = (control.max - control.value) / mmPerTurn;
        if (![turnsAtMin, turnsAtMax, mmPerTurn].every(Number.isFinite)) continue;
        const input = document.createElement("input");
        input.type = "number";
        input.min = String(Math.min(turnsAtMin, turnsAtMax));
        input.max = String(Math.max(turnsAtMin, turnsAtMax));
        input.step = "any";
        input.value = "0";
        input.dataset.motionTurns = joint.path;
        input.id = state.number.id + "-turns-" + state.rotations.length;
        const label = document.createElement("label");
        label.htmlFor = input.id;
        label.textContent = joint.path + " (turns)";
        const lead = document.createElement("small");
        lead.id = input.id + "-lead";
        lead.textContent = "+1 turn changes " + control.label + " by " + mm(mmPerTurn) + ".";
        input.setAttribute("aria-describedby", "motion-turn-sense " + lead.id);
        input.onchange = () => {
            const turns = input.valueAsNumber;
            // Exact endpoints avoid floating-point overshoot when the lead is fractional.
            const value = turns === turnsAtMin ? control.min : turns === turnsAtMax ? control.max
                : control.value + turns * mmPerTurn;
            if (!input.validity.valid || !Number.isFinite(value) || value < control.min || value > control.max) {
                const limits = input.min + " to " + input.max + " turns";
                syncMotionDriver(state, state.value);
                el("motion-status").textContent = joint.path + " allows " + limits + ". The pose is unchanged.";
                return;
            }
            syncMotionDriver(state, value);
            setMotionInputs();
        };
        input.onkeydown = (event) => {
            if (event.key === "Enter") {
                event.preventDefault();
                input.blur();
            }
        };
        row.append(label, input, lead);
        state.rotations.push({input, mmPerTurn});
        el("motion-turn-sense").hidden = false;
    }
}
function configureMotion() {
    if (!data.motion?.controls?.length) return;
    for (const track of data.motion.tracks?.tracks ?? []) {
        const prefix = track.path + "/";
        motionTrackLeaves.set(track.path, Array.from(occurrences.keys()).filter(path=>path===track.path || path.startsWith(prefix)));
    }
    el("motion-open").hidden=false;
    el("motion-open").onclick=()=>setPanelVisibility("motion",el("motion-panel").hidden);
    el("motion-close").onclick=()=>{setPanelVisibility("motion",false);el("motion-open").focus();};
    el("motion-reset").onclick=resetMotion;
    for (const control of data.motion.controls) {
        const row=document.createElement("div"), label=document.createElement("label");
        row.className="motion-control";
        label.textContent=control.label+" ("+control.unit+")";
        const number=document.createElement("input"), slider=document.createElement("input");
        const state={control,number,slider,value:control.value,rotations:[]};
        motionInputs.set(control.id,state);
        number.type="number"; slider.type="range"; number.id="motion-value-"+motionInputs.size;
        label.htmlFor=number.id;
        for (const input of [number,slider]) {
            input.min=String(control.min); input.max=String(control.max); input.step="any";
            input.value=String(control.value); input.dataset.motionDriver=control.id;
            input.setAttribute("aria-label",label.textContent);
            input.oninput=()=>{
                if (!input.validity.valid || !Number.isFinite(input.valueAsNumber)) return;
                syncMotionDriver(state, input.valueAsNumber, input);
                setMotionInputs();
            };
        }
        number.onchange=()=>{
            if (!number.validity.valid || !Number.isFinite(number.valueAsNumber)) {
                number.reportValidity();
                number.value=String(state.value);
            } else if (state.value!==number.valueAsNumber) number.oninput();
        };
        row.append(label,number,slider);
        addTurnControls(row,state);
        el("motion-controls").append(row);
    }
}
