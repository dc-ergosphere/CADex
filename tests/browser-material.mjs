import assert from "node:assert/strict";
import {writeFile} from "node:fs/promises";
import {join} from "node:path";
import {pathToFileURL} from "node:url";

export async function materialProof({workspace, cli, navigate, evaluate, mode, select, click, panel, worldPoint, screenshot}) {
    const original = join(workspace, "material-before.json"), revised = join(workspace, "material-after.json");
    const folder = join(workspace, "material-review");
    const plate = x => ({
        format:"cadex/1", units:"mm", parts:[{id:"plate",features:[
            {id:"stock",op:"box",size:[40,30,8]},
            {id:"hole",op:"holes",diameter:6,centers:[[x,15,0]]}
        ]}]
    });
    await writeFile(original,JSON.stringify(plate(8)));
    await writeFile(revised,JSON.stringify(plate(30)));
    await cli(["compare-material",original,revised,"plate",folder]);
    await navigate(pathToFileURL(join(folder,"comparison.html")).href);
    await select("#view","top");
    await mode("solid");
    await click("#fit");
    const visible = () => evaluate("Array.from(occurrences.values()).filter(x=>x.visible).map(x=>x.path).sort()");
    assert.deepEqual(await visible(),["Added","Removed"]);
    const picture = await screenshot("material-change-regions");
    const sample = async point => {
        const pixel = await worldPoint(point);
        const scale = picture.width / await evaluate("innerWidth");
        const offset = (Math.round(pixel.y * scale) * picture.width + Math.round(pixel.x * scale)) * picture.channels;
        return Array.from(picture.rgb.subarray(offset,offset+3));
    };
    const blue = await sample([8,15,8]), orange = await sample([30,15,8]);
    assert.ok(blue[2]>blue[0]+25,`filled former hole: ${blue}`);
    assert.ok(orange[0]>orange[2]+25,`new opening: ${orange}`);
    await panel(true);
    await click('[data-visible="Retained"]');
    assert.deepEqual(await visible(),["Added","Removed","Retained"]);
    await click('[data-isolate="Retained"]');
    assert.deepEqual(await visible(),["Retained"]);
    await panel(false);
    await screenshot("material-change-retained");
    return {added_rgb:blue,removed_rgb:orange};
}
