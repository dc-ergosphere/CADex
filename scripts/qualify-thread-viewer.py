"""Exercise the two installed feed screws, their longitudinal sections and real offline motion.
Use an issued detailed stage HTML and the envelope stage's native pose reference JSON.
"""
import argparse
from hashlib import sha256
import importlib.util
import json
import math
from pathlib import Path
from urllib.parse import urlencode
import numpy as np
from playwright.sync_api import sync_playwright

module_file = Path(__file__).with_name("qualify-viewer-motion.py")
spec = importlib.util.spec_from_file_location("motion_qa", module_file)
qa = importlib.util.module_from_spec(spec)
spec.loader.exec_module(qa)

def link(viewer, axis):
    if axis == "X":
        paths = ["spindle", "slide/block"]
        section, detail = "y,0,higher", "30,0,21,4.5,0,0"
    else:
        paths = ["slide/upper/spindle", "slide/upper/slide"]
        section, detail = "x,30,lower", "30,-20,55,4.5,90,0"
    return viewer.as_uri() + "#" + urlencode([
        ("show", paths[0]), ("show", paths[1]), ("section", section),
        ("detail", detail), ("overall", "0")])

def inspect_cut(page, axis, travel):
    return page.evaluate("""([axis,travel])=>{
        const paths=axis==="X"?["spindle","slide/block"]:["slide/upper/spindle","slide/upper/slide"];
        const m=data.motion.rest[paths[0]];
        const probes=[];
        for(let i=25;i<=34;i++) for(const [offset,label] of [[0.25,"spindle"],[0.50,"gap"],[0.75,"nut"]]){
            const point=local(motionPoint(m,[i+offset+travel,0,2.68]));
            const inside=paths.map(p=>viewerSectionContains(cut,occurrences.get(p),point));
            probes.push({label,inside});
        }
        return {probes,paths,visible:[...occurrences.values()].filter(o=>o.visible).map(o=>o.path),
                cap_closed:paths.map(p=>cut.sections.get(occurrences.get(p))?.closed)};
    }""", [axis,travel])

def run(mode, playwright, viewer, refs, output, chrome):
    sw=["--use-gl=angle","--use-angle=swiftshader","--enable-unsafe-swiftshader"]
    args=sw if mode=="webgl2" else ["--disable-webgl"]
    errors=[]
    with playwright.chromium.launch(executable_path=chrome, args=args) as browser:
        context=browser.new_context(offline=True,viewport={"width":1280,"height":840})
        p=context.new_page()
        p.on("pageerror",lambda error: errors.append(str(error)))
        p.on("request",lambda req: errors.append(req.url) if req.url.startswith(("http:","https:","ws:","wss:")) else None)
        p.goto(viewer.as_uri())
        p.wait_for_selector("#viewport[data-ready=true]",timeout=60000)
        assert p.locator("#viewport").get_attribute("data-renderer")==mode
        # The project revisions differ in solid surfaces; installed rest frames should agree.
        actual=p.evaluate("data.motion.rest")
        home=refs[0]["placements"]
        assert set(home)==set(actual) and len(actual)==22
        for name in home: np.testing.assert_allclose(actual[name],home[name],atol=1e-10,rtol=0)
        p.locator("#motion-open").click()
        pose_totals=[]
        home_np={name:np.array(m).reshape(4,4) for name,m in home.items()}
        for row in refs:
            qa.set_position(p,"x",row["x_mm"]);qa.set_position(p,"y",row["y_mm"]);qa.next_frame(p)
            current={name:np.array(v).reshape(4,4) for name,v in row["placements"].items()}
            sample=qa.mesh_result(p,current,home_np)
            pose_totals.append({"x_mm":row["x_mm"],"y_mm":row["y_mm"],"leaf_count":len(current),
                                "vertices":sum(o["mesh_vertices"] for o in sample["occurrences"].values()),
                                "worst_mm":max(o["maximum_error_mm"] for o in sample["occurrences"].values())})
        sections=[]
        for axis in ["X","Y"]:
            p.goto(link(viewer,axis))
            qa.next_frame(p)
            if p.locator("#motion-panel").is_visible():
                p.locator("#motion-close").click()
            for travel in [0,.25]:
                if travel:
                    p.locator("#motion-open").click()
                    path = "spindle" if axis == "X" else "slide/upper/spindle"
                    turns = p.locator(f'input[data-motion-turns="{path}"]')
                    assert float(turns.input_value()) == 0
                    turns.fill("-0.25")
                    turns.press("Enter")
                    driver = f'[data-motion-driver="{axis.lower()}_position"]'
                    for kind in ["number", "range"]:
                        assert float(p.locator(f'input[type={kind}]{driver}').input_value()) == travel
                    turns.fill("1")
                    turns.press("Tab")
                    assert float(turns.input_value()) == -0.25
                    assert "allows" in p.locator("#motion-status").inner_text()
                    p.locator("#motion-close").click()
                    qa.next_frame(p)
                report=inspect_cut(p,axis,travel)
                assert set(report["visible"])==set(report["paths"]),report
                assert all(report["cap_closed"]),report
                expected={"spindle":[True,False],"nut":[False,True],"gap":[False,False]}
                failures=[v for v in report["probes"] if v["inside"]!=expected[v["label"]]]
                assert not failures,(axis, travel, failures)
                sections.append({"axis":axis,"travel_mm":travel,"cross_section_witnesses":len(report["probes"])})
                if not travel:
                    p.screenshot(path=output/(mode+"-"+axis+"-section.png"))
            p.locator("#motion-open").click()
            p.locator("#motion-reset").click()
            assert [float(v.input_value()) for v in p.locator("[data-motion-turns]").all()] == [0, 0]
            p.locator("#motion-close").click()
        assert not errors,errors
        return {"renderer":mode,"browser":browser.version,"poses":pose_totals,"sections":sections,"browser_errors":errors}

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("viewer",type=Path)
    parser.add_argument("pose_reference",type=Path)
    parser.add_argument("output",type=Path)
    parser.add_argument("--renderer",choices=["webgl2","canvas2d"],required=True)
    parser.add_argument("--chrome",default="C:/Program Files/Google/Chrome/Application/chrome.exe")
    a=parser.parse_args(); a.output.mkdir(parents=True,exist_ok=True)
    with sync_playwright() as playwright:
        result=run(a.renderer,playwright,a.viewer.resolve(),json.loads(a.pose_reference.read_bytes())["poses"],a.output,a.chrome)
    result["viewer_sha256"]=sha256(a.viewer.read_bytes()).hexdigest()
    (a.output/(a.renderer+".json")).write_text(json.dumps(result,indent=2)+"\n",encoding="utf8")
    print(a.renderer,"passed",result["viewer_sha256"])

if __name__=="__main__":
    main()
