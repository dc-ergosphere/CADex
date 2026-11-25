// Optional browser qualification. Node 20 uses --experimental-websocket.
import assert from "node:assert/strict";
import {spawn} from "node:child_process";
import {mkdtemp,readFile,writeFile,rm,realpath} from "node:fs/promises";
import {tmpdir} from "node:os";
import {join,resolve,basename,dirname} from "node:path";
import {createInterface} from "node:readline";
import {once} from "node:events";
import {setTimeout as wait} from "node:timers/promises";

const tempRoot = await realpath(tmpdir());
const workspace = await mkdtemp(join(tempRoot,"cadex-browser-qa-"));
const browser = process.env.BROWSER_EXE || "C:/Program Files/Google/Chrome/Application/chrome.exe";
const cadex = resolve(process.env.CADEX_EXE || "target/debug/cadex.exe");
const project = join(workspace,"project.json");
let server, chrome, connection;
async function until(fn) {
    for (let i=0; i<120; i++) {
        const result=await fn();
        if (result) return result;
        await wait(250);
    }
    throw Error("Browser qualification timed out");
}
try {
    const design=JSON.parse(await readFile("examples/plate.json","utf8"));
    await writeFile(project,JSON.stringify(design));
    server=spawn(cadex,["watch",project,"plate","--port","0"],{windowsHide:true});
    const lines=createInterface({input:server.stdout});
    const [line]=await once(lines,"line");
    const {url,revision}=JSON.parse(line).result;
    const profile=join(workspace,"profile");
    chrome=spawn(browser,["--headless","--disable-gpu","--no-first-run","--disable-extensions",
        "--remote-debugging-port=0","--window-size=1000,700","--user-data-dir="+profile,url],{windowsHide:true,stdio:"ignore"});
    const info=await until(()=>readFile(join(profile,"DevToolsActivePort"),"utf8").catch(()=>null));
    const port=info.split("\n")[0].trim();
    const tab=await until(async()=>(await (await fetch("http://127.0.0.1:"+port+"/json/list")).json()).find(t=>t.type==="page"&&t.url.startsWith(url)));
    connection=new WebSocket(tab.webSocketDebuggerUrl);
    await once(connection,"open");
    const pending=new Map();
    let counter=0;
    connection.onmessage=({data})=>{const packet=JSON.parse(data); if (pending.has(packet.id)){pending.get(packet.id)(packet);pending.delete(packet.id);}};
    async function call(method,params={}){
        const id=++counter;
        const response=new Promise(done=>pending.set(id,done));
        connection.send(JSON.stringify({id,method,params}));
        const packet=await response;
        if (packet.error) throw Error(packet.error.message);
        return packet.result;
    }
    async function evaluate(expression){
        const {result,exceptionDetails}=await call("Runtime.evaluate",{expression,returnByValue:true});
        if (exceptionDetails) return null;
        return result.value;
    }
    await until(()=>evaluate("typeof hits !== 'undefined' && hits?.some(x=>x>=0)"));
    const [x,y]=await evaluate("[innerWidth/2,innerHeight/2]");
    await call("Input.dispatchMouseEvent",{type:"mousePressed",x,y,button:"left",clickCount:1});
    await call("Input.dispatchMouseEvent",{type:"mouseReleased",x,y,button:"left",clickCount:1});
    const selection=await until(async()=>(await (await fetch(url+"/selection")).json()).selection);
    assert.equal(selection.part,"plate");
    assert.equal(selection.occurrence,"plate");
    assert.equal(selection.point_mm.length,3);
    const resolved=spawn(cadex,["surface",project,"plate",...selection.point_mm.map(String)],{windowsHide:true});
    let response="";for await (const chunk of resolved.stdout) response+=chunk;
    assert.ok(JSON.parse(response).result.matches.length>0);
    design.parts[0].parameters.width=140;
    await writeFile(project,JSON.stringify(design));
    await until(()=>evaluate("data.revision!="+JSON.stringify(revision)+" && document.querySelector('output').textContent.startsWith('140')"));
    assert.equal((await (await fetch(url+"/selection")).json()).selection,null);
    console.log("PASS: rendered, picked, resolved native face, refreshed width and cleared stale selection");
} finally {
    connection?.close();
    for (const child of [chrome,server]) if (child && child.exitCode===null) {
        const stopped=once(child,"exit").catch(()=>{});
        child.kill();
        await Promise.race([stopped,wait(1500)]);
    }
    const actual=await realpath(workspace);
    if (dirname(actual)===tempRoot && basename(actual).startsWith("cadex-browser-qa-")) {
        await rm(actual,{recursive:true,force:true,maxRetries:6,retryDelay:300});
    }
}
