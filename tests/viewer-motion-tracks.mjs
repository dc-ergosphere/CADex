import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { runInNewContext } from "node:vm";

const js = await readFile(new URL("../src/viewer-motion.js", import.meta.url), "utf8");
const table = {control:"rack", positions:[-20,0,30], tracks:[{
    path:"wheel", pivot:[100,-50,20], poses:[
        [-2,0,0,0,0,0,1],
        [0,0,0,0,0,0,1],
        // Negative quaternion encodes the same +90 degree rotation about Z.
        [6,3,0,0,0,-Math.SQRT1_2,-Math.SQRT1_2]
    ]
}]};
const {applySampledTracks,motionTrackLeaves,motionInputs,motionPoint} = runInNewContext(
    js + "\n;({applySampledTracks,motionTrackLeaves,motionInputs,motionPoint})",
    {data:{motion:{tracks:table}}},
);
const wheelLeaves = ["wheel/hub","wheel/tyre"];
motionTrackLeaves.set("wheel", wheelLeaves);
const input = {control:{value:0},value:0};
motionInputs.set("rack",input);
function at(value) {
    input.value=value;
    const transforms=new Map([["fixed",null]]);
    applySampledTracks(transforms);
    assert.equal(transforms.get("fixed"),null);
    assert.equal(transforms.get(wheelLeaves[0]),transforms.get(wheelLeaves[1]));
    return transforms.get(wheelLeaves[0]);
}
function close(actual, expected) {
    assert.equal(actual.length,expected.length);
    actual.forEach((n,i)=>assert.ok(Math.abs(n-expected[i])<1e-9, `${n} vs ${expected[i]}`));
}
assert.equal(at(0),undefined);
close(motionPoint(at(-20),[110,-50,20]),[108,-50,20]);
close(motionPoint(at(30),[110,-50,20]),[106,-37,20]);
close(motionPoint(at(15),[110,-50,20]),[103+Math.sqrt(50),-48.5+Math.sqrt(50),20]);
close(motionPoint(at(15),table.tracks[0].pivot),[103,-48.5,20]);
