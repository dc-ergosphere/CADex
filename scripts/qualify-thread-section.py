"""Render a scaled inspection section from measured STEP flank profiles.

First run with FreeCAD's Python and 'sample', then with Matplotlib and 'plot':
python scripts/qualify-thread-section.py sample path/to/xy_stage.step outdir
python scripts/qualify-thread-section.py plot path/to/xy_stage.step outdir
"""
import argparse
import hashlib
import json
from pathlib import Path

def sample(step, out):
    import importlib.util
    module = Path(__file__).with_name('check-stage-thread-fidelity.py')
    spec = importlib.util.spec_from_file_location('stage_readback', module)
    reader = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(reader)
    solids = reader.Part.read(str(step)).Solids
    frame = reader.Frame('X', 0)
    result = {'source_sha256': hashlib.sha256(step.read_bytes()).hexdigest(),
              'azimuth_degrees': 17, 'axis': 'X', 'unit': 'mm'}
    for name, ext in [('screw', frame.spindle_extents), ('nut', frame.carrier_extents)]:
        obj = reader.solid_with_extents(solids, ext)
        result[name] = reader.Profile(obj, frame, 17, 27.11, 31.11).segments
    (out/'section-profile.json').write_text(json.dumps(result,indent=2),encoding='utf8')

def plot(step, out):
    import matplotlib
    matplotlib.use('Agg')
    import matplotlib.pyplot as plt
    data=json.loads((out/'section-profile.json').read_bytes())
    assert data['source_sha256']==hashlib.sha256(step.read_bytes()).hexdigest()
    fig, ax=plt.subplots(figsize=(10.5,5.1))
    fig.subplots_adjust(left=.088,right=.97,top=.78,bottom=.22)
    fig.text(.088,.91,'X-axis feed screw and bronze nut',size=20,weight='bold',color='#192c35')
    fig.text(.088,.85,'Longitudinal section through four working turns at the home position',size=12,color='#334d58')
    poly={}
    for key,color,limit in [('screw','#638295',1.97),('nut','#c79d62',3.44)]:
        segments=data[key];xx=[];rr=[]
        for x0,x1,r0,r1 in segments:
            xx.extend([x0,x1]);rr.extend([r0,r1])
        ax.fill_between(xx,rr,limit,color=color,linewidth=0)
        ax.plot(xx,rr,color='#283b42',lw=.9)
        poly[key]=xx,rr
    ax.set(xlim=(27.11,31.11),ylim=(1.97,3.44),xlabel='Axial station on the spindle (mm)',ylabel='Radius (mm)',aspect='equal')
    ax.text(27.24,2.07,'4140 steel spindle',color='white',weight='bold')
    ax.text(27.24,3.25,'C93200 bronze carriage',color='#322c25',weight='bold')
    ax.spines[['right','top']].set_visible(False)
    ax.tick_params(length=3,color='#70848c')
    fig.text(.088,.082,'The white band is the clearance between the two STEP solids. Both axes use the same scale.',size=10)
    fig.text(.088,.038,'X60   /   M6 × 1 RH   /   section azimuth 17°   /   separate STEP readback in FreeCAD',size=9,color='#56666c')
    fig.savefig(out/'X60-thread-section.pdf')
    fig.savefig(out/'X60-thread-section.png',dpi=150)
    plt.close(fig)

if __name__=='__main__':
    ap=argparse.ArgumentParser(description=__doc__);ap.add_argument('operation',choices=['sample','plot'])
    ap.add_argument('step',type=Path);ap.add_argument('out',type=Path);a=ap.parse_args();a.out.mkdir(parents=True,exist_ok=True)
    (sample if a.operation=='sample' else plot)(a.step.resolve(),a.out.resolve())
