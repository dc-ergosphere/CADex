"""Generate baseline/revised fabrication packages and inspect them with FreeCAD and PyMuPDF."""
import argparse
import csv
import hashlib
import json
import math
from pathlib import Path
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]


def close(actual, expected, tolerance=1e-5):
    assert abs(actual - expected) <= tolerance, (actual, expected, tolerance)


def save(path, data):
    path.write_text(json.dumps(data, indent=2), encoding="utf-8")


def nominal(name, pitch):
    # Independent drawing calculation. Return's 3:4:5 climb turns into +Z
    # through acos(0.6), with R*tan(theta/2)=8. All other setbacks are 16.
    if name == "supply_tube":
        return ([44, 24, 48, pitch-152, 24, 44], [90]*5, [0,-90,-90,90,180])
    return ([44, 46, 14, pitch-152, 24, 44], [90,math.degrees(math.acos(0.6)),90,90,90], [0,90,90,-90,180])


def inspect_step(kit, pitch):
    import FreeCAD as App
    import Part
    V=App.Vector
    model=kit/"models"
    all_steps={}
    for path in sorted(model.glob("*.step")):
        s=Part.read(str(path))
        assert s.Solids
        for solid in s.Solids:
            assert solid.isValid() and solid.isClosed()
            solid.check(True)
        all_steps[path.stem]={"solids":len(s.Solids),"volume_mm3":s.Volume}
    assert len(all_steps)==9 and all_steps["water_loop"]["solids"]==12
    inlet=Part.read(str(model/"inlet_manifold.step"))
    header=Part.read(str(model/"crossover_manifold.step"))
    plate=Part.read(str(model/"base_plate.step"))
    report={}
    installed={}
    for name, sign in [("supply_tube",-1),("return_tube",1)]:
        straight,angles,rolls=nominal(name,pitch)
        shape=Part.read(str(model/(name+".step")))
        annulus_area=7*math.pi
        expected_cut=sum(straight)+sum(math.radians(a)*16 for a in angles)
        close(shape.Volume/annulus_area,expected_cut,0.0001)
        faces=[f for f in shape.Faces if f.Surface.TypeId=="Part::GeomCylinder"]
        bends=[f for f in shape.Faces if f.Surface.TypeId=="Part::GeomToroid"]
        ends=[f for f in shape.Faces if f.Surface.TypeId=="Part::GeomPlane"]
        assert len(faces)==12 and len(bends)==10 and len(ends)==2
        for f in ends:
            close(f.Area,annulus_area)
        for radius in (3,4):
            straight_lengths=sorted(f.Area/(2*math.pi*radius) for f in faces if abs(f.Surface.Radius-radius)<1e-6)
            assert len(straight_lengths)==6
            for a,b in zip(straight_lengths,sorted(straight)):
                close(a,b)
            bend_angles=[]
            for f in bends:
                close(f.Surface.MajorRadius,16)
                if abs(f.Surface.MinorRadius-radius)<1e-6:
                    bend_angles.append(math.degrees(f.Area/(2*math.pi*radius*16)))
            assert len(bend_angles)==5
            for a,b in zip(sorted(bend_angles),sorted(angles)):
                close(a,b)
        fits=[]
        for obj,origin,axis_z,z0 in [(inlet,0,30,0),(header,pitch,110,-12)]:
            # Coordinates of imported cylinder centre axes and axial intervals
            # measured from their trimmed circular boundaries, independent of STEP entity IDs.
            def cylinder_at(f,r):
                return (f.Surface.TypeId=="Part::GeomCylinder" and abs(f.Surface.Radius-r)<1e-6
                    and abs(abs(f.Surface.Axis.x)-1)<1e-7 and abs(f.Surface.Center.y-sign*18)<1e-6
                    and abs(f.Surface.Center.z-axis_z)<1e-6)
            shaft=[f for f in faces if cylinder_at(f,4)]
            seat=[f for f in obj.Faces if cylinder_at(f,4.05) and abs(f.BoundBox.XMin-z0)<1e-5]
            assert len(shaft)==1 and len(seat)==1
            seat=seat[0]
            shaft=shaft[0]
            a,b=seat.BoundBox.XMin+origin,seat.BoundBox.XMax+origin
            overlap=min(shaft.BoundBox.XMax,b)-max(shaft.BoundBox.XMin,a)
            close(a,z0+origin)
            close(overlap,12)
            gap=seat.Surface.Radius-shaft.Surface.Radius
            close(gap,.05)
            fits.append({"cup_world_x_mm":[a,b],"engagement_mm":overlap,"radial_gap_mm":gap,
                         "axis_angle_deg":math.degrees(math.acos(min(1,abs(seat.Surface.Axis.dot(shaft.Surface.Axis)))))})
        # Anchor bend-plane traversal to a physical point on every outside tangent circle.
        points=[V(0,sign*18,30),V(60,sign*18,30),V(60,sign*74,30 if sign==-1 else 72),
                V(60,sign*74,110),V(pitch-60,sign*74,110),V(pitch-60,sign*18,110),V(pitch,sign*18,110)]
        dirs=[(b-a).normalize() for a,b in zip(points,points[1:])]
        measured_normals=[]
        measured_rolls=[]
        for i,(u,v) in enumerate(zip(dirs,dirs[1:])):
            n=u.cross(v).normalize()
            turn=u.getAngle(v)
            start=points[i+1]-u*16*math.tan(turn/2)
            center=start+n.cross(u)*16
            torus=[f for f in bends if abs(f.Surface.MinorRadius-4)<1e-6 and (f.Surface.Center-center).Length<1e-5]
            assert len(torus)==1
            actual=torus[0].Surface.Axis
            if actual.dot(n)<0: actual=-actual
            close(actual.dot(n),1)
            rims=[e.Curve.Center for e in torus[0].Edges if e.Curve.TypeId=="Part::GeomCircle" and abs(e.Curve.Radius-4)<1e-6]
            assert any((start-c).Length<1e-5 for c in rims)
            end=points[i+1]+v*16*math.tan(turn/2)
            assert any((end-c).Length<1e-5 for c in rims)
            roll=0 if not measured_normals else math.degrees(math.atan2(u.dot(measured_normals[-1].cross(actual)),measured_normals[-1].dot(actual)))
            if abs(abs(roll)-180)<1e-6:roll=180
            close(roll,rolls[i])
            measured_normals.append(actual)
            measured_rolls.append(roll)
        # Both annular end faces have open centres and pass a 6 mm bore.
        for x,z in [(0,30),(pitch,110)]:
            end=next(f for f in ends if abs(f.CenterOfMass.x-x)<1e-5)
            close(end.CenterOfMass.y,sign*18)
            close(end.CenterOfMass.z,z)
            assert len(end.Wires)==2
        installed[name]=shape
        report[name]={"drawn_cut_mm":expected_cut,"volume_derived_cut_mm":shape.Volume/annulus_area,
                      "straight_lengths_mm":straight,"bend_angles_deg":angles,"signed_rolls_deg":measured_rolls,
                      "tangent_socket_fits":fits,"analytic_faces":{"cylinders":12,"tori":10,"annular_ends":2},
                      "base_clearance_mm":shape.distToShape(plate)[0]}
        close(report[name]["base_clearance_mm"],26)

    separation=installed["supply_tube"].distToShape(installed["return_tube"])[0]
    close(separation,28)
    root=Part.read(str(model/"water_loop.step"))
    def in_material(point):
        return any(s.isInside(point,1e-7,True) for s in root.Solids)
    water=[]
    for y in [-18,18]:
        water.extend(V(x,y,30) for x in [-42,-36,-23,-18,-15,-10,-5,0,6,12])
        water.extend(V(pitch+x,y,110) for x in [-12,-6,0,3,6,8])
    water.extend(V(pitch+8,y,110) for y in range(-18,19))
    assert not any(in_material(q) for q in water)
    assert all(in_material(q) for q in [V(-5,-18,34),V(pitch+8,-31,110),V(pitch+8,26,110)])
    seat_pattern={}
    for diameter,xs,ys in [(6.6,[-23,pitch+23],[-47,47]),(4,[-3,pitch+3],[-40,40])]:
        fs=[f for f in plate.Faces if f.Surface.TypeId=="Part::GeomCylinder" and abs(f.Surface.Radius-diameter/2)<1e-6]
        assert len(fs)==4
        observed=sorted((round(f.Surface.Center.x,6),round(f.Surface.Center.y,6)) for f in fs)
        assert observed==[(x,y) for x in xs for y in ys]
        seat_pattern[str(diameter)]=observed
    return {"reader":"FreeCAD "+'.'.join(App.Version()[:3]),"pitch_mm":pitch,"all_step_files":all_steps,
            "circuits":report,"tube_to_tube_mm":separation,"mount_centers_mm_by_diameter":seat_pattern,
            "clear_lumen_samples_in_manifolds_and_tail_stubs":len(water),"positive_material_control_samples":3}


def qualify(args):
    import fitz
    out=args.out.resolve()
    out.mkdir(parents=True,exist_ok=False)
    exe=args.cadex.resolve()
    source=ROOT/"examples"/"water-loop.json"
    before=out/"baseline.json"
    after=out/"revised.json"
    shutil.copyfile(source,before)
    shutil.copyfile(source,after)
    sha=lambda p:hashlib.sha256(p.read_bytes()).hexdigest()
    rev=sha(before)
    def run(label,*arguments):
        p=subprocess.run([str(exe),*map(str,arguments)],capture_output=True)
        (out/(label+".json")).write_bytes(p.stdout)
        d=json.loads(p.stdout)
        if p.returncode or not d["ok"]:
            raise RuntimeError((arguments,d,p.stderr))
        return d["result"]
    edits=out/"change.json"
    save(edits,[{"op":"parameter.set","name":"stand_pitch","value":300}])
    invalid=out/"insufficient-tangent.json"
    save(invalid,[{"op":"parameter.set","name":"stand_pitch","value":145}])
    rejection=subprocess.run([str(exe),"apply",str(before),str(invalid),"--revision",rev],capture_output=True)
    (out/"rejected-short-order.json").write_bytes(rejection.stdout)
    result=json.loads(rejection.stdout)
    assert rejection.returncode and not result["ok"] and "Insufficient straight tangent" in result["error"]
    assert sha(before)==rev
    run("preview","apply",after,edits,"--preview")
    assert sha(after)==rev
    run("commit","apply",after,edits,"--revision",rev)
    run("change-comparison","compare",before,after)
    for pitch,project in [(240,before),(300,after)]:
        kit=out/f"kit-{pitch}"
        run(f"package-{pitch}","package",project,kit)
        run(f"integrity-{pitch}","verify-package",kit,"--manufacturing")
        inspection=out/f"step-measurements-{pitch}.json"
        subprocess.run([str(args.freecad_python),str(Path(__file__).resolve()),"--inspect",str(kit),str(pitch),str(inspection)],check=True)
        measures=json.loads(inspection.read_bytes())
        report=run(f"bends-{pitch}","bend-schedule",project,"water_loop","--csv",out/f"routing-{pitch}.csv")
        with (kit/"cuts"/"water_loop.csv").open(newline="") as stream:
            cuts={r["ref"]:r for r in csv.DictReader(stream)}
        assert len(report["routes"])==len(cuts)==2
        for row in report["routes"]:
            name=row["ref"]
            calc=measures["circuits"][name]
            close(row["stock_length_mm"],calc["drawn_cut_mm"])
            cut=cuts[name]
            assert cut["mark"]==row["mark"] and int(cut["quantity"])==row["quantity"]==1
            close(float(cut["total_stock_mm"]),calc["volume_derived_cut_mm"])
            with (kit/"bends"/(name+".csv")).open(newline="") as stream:
                operations=list(csv.DictReader(stream))
            assert len(operations)==11
            close(float(operations[-1]["developed_end_mm"]),row["stock_length_mm"])
            for op,expected in zip(operations[::2],calc["straight_lengths_mm"]):
                assert op["kind"]=="straight"
                close(float(op["length_mm"]),expected)
            for op,angle,roll in zip(operations[1::2],calc["bend_angles_deg"],calc["signed_rolls_deg"]):
                assert op["kind"]=="bend"
                close(float(op["bend_deg"]),angle)
                close(float(op["roll_deg"]),roll)
        book=out/f"water-loop-{pitch}.pdf"
        pages=run(f"book-{pitch}","drawing-book",project,book)["pages"]
        with fitz.open(book) as pdf:
            assert len(pdf)==len(pages)==9
            print_report=[]
            for meta,page in zip(pages,pdf):
                with fitz.open(kit/"sheets"/(meta["drawing"]+".pdf")) as individual:
                    assert meta["number"] in page.get_text()
                    assert abs(page.rect.width*25.4/72-420)<.01 and abs(page.rect.height*25.4/72-297)<.01
                    spans=[s for b in page.get_text("dict")["blocks"] if "lines" in b for l in b["lines"] for s in l["spans"]]
                    assert all(page.rect.contains(fitz.Rect(s["bbox"])) for s in spans)
                    pix=page.get_pixmap(dpi=96)
                    assert pix.samples==individual[0].get_pixmap(dpi=96).samples
                    print_report.append({"drawing":meta["drawing"],"number":meta["number"],"page":meta["page"],
                                         "a3":True,"all_text_on_page":True,"matches_packaged_pdf":True,
                                         "minimum_text_size_pt":min(s["size"] for s in spans)})
                    if pitch==300:
                        pix.save(out/f"print-{meta['drawing']}.png")
            save(out/f"print-check-{pitch}.json",print_report)
        run(f"image-{pitch}","capture",project,"water_loop",out/f"fixture-{pitch}.png","--view","iso","--mode","edges")
    assert sha(before)==rev==sha(source)
    print("Both packages, nine-page drawing books, native checks, independent STEP and stock schedules passed.")


if __name__=="__main__":
    if len(sys.argv)>1 and sys.argv[1]=="--inspect":
        save(Path(sys.argv[4]),inspect_step(Path(sys.argv[2]),int(sys.argv[3])))
    else:
        ap=argparse.ArgumentParser(description=__doc__)
        ap.add_argument("--cadex",type=Path,required=True)
        ap.add_argument("--freecad-python",type=Path,required=True)
        ap.add_argument("--out",type=Path,required=True)
        qualify(ap.parse_args())
