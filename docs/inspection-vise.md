# Configurable inspection vise

The editable master builds an 18-piece, hand-operated bench vise. A stationary jaw is integral with the aluminium base. Two Ø6 mm rods guide the moving jaw, whose tapped centre engages a right-hand M8 × 1.25 spindle. An integral thrust collar and a pinned, bottomed handwheel retain the spindle on either side of a removable bearing bridge. Replaceable face plates use countersunk screws. [Editable master](../examples/inspection-vise.json)

| Configuration | Working opening | Face width × height | Face drawing |
|---|---:|---:|---|
| ThinGauge | 6 mm | 40 × 16 mm | IV-204-W40-H16 |
| WidePart | 32 mm | 48 × 20 mm | IV-204-W48-H20 |

Both configurations have 0–40 mm of working travel. Four Ø5.50 mm through holes accept installation-supplied M5 bench fasteners on a 115 × 40 mm pattern. Their centres are at X5 and X120, Y−20 and Y+20, relative to the left end and centreline. Select fastener length, backing and access for the installation. The design provides dimensional and kinematic evidence for manual inspection work. No clamping-force rating has been established.

## Use the issued family

```powershell
cadex configurations examples/inspection-vise.json --validate
cadex configure examples/inspection-vise.json WidePart wide.json
cadex check-report wide.json lead_engagement
cadex check-report wide.json thrust_endplay
cadex check-report wide.json bridge_overtravel_margin
cadex capture wide.json inspection_vise service.png --mode edges --explode drive_service
cadex drawing-book wide.json shop-book.pdf
cadex package-family examples/inspection-vise.json orders --manufacturing
cadex verify-family orders --manufacturing
```

Each variant contains a source snapshot, part and installed STEP models, nine shop sheets, a top-level ordering CSV and an interactive assembly view. The opening, profile of the inserts, drawing marks and screw phase resolve from the master parameters. An increase of 1.25 mm in opening turns the stationary spindle through one negative revolution about the positive X axis. The saved service view withdraws the spring pin 40 mm along its own axis at the selected phase, and moves the handwheel 36 mm off its journal. [Configuration workflow](configurations.md) · [Inspection presets](viewer.md#exploded-drawing-views)

## Manufacture and assemble

| Sheets | Work |
|---|---|
| IV-100-W… and IV-101-W… | Installed assembly, parts list, bolt pattern and service sequence |
| IV-201 and IV-202 | Machined base and removable bearing bridge |
| IV-203 and IV-204-W…-H… | Sliding jaw with drive nut and matched pair of face plates |
| IV-205, IV-206 and IV-207 | Two matched guide rods, lead spindle and handwheel |

Machine the two pairs of rod supports on common axes with the bridge seated in its pocket. Use the paired drill flats on the rods and spindle for cross drilling. Match each guide rod to its installed orientation and match the handwheel to its spindle. A machinist can remove the bridge to fit the one-piece threaded spindle and nut.

Thread the moving jaw onto the spindle and slide the bridge onto the rear journal. Lower the group into the base pocket. Start the two recessed underside bridge screws. Pass the rods through the bridge and moving jaw into the blind front seats, align the cross holes, secure the bridge and fit the two rod pins. Seat the handwheel against the spindle end, align the cross hole and fit its pin. Fit the face plates and inspect the working opening and axial float before mounting the vise to the bench. For service, the two holes beneath the guide pins give a straight punch path through the base.

The order CSV calls for six BelMetric SF4X12 flat socket screws and three Accu HSP-2-12-A1 slotted pins. The screw envelope has a 12 mm overall length, Ø8 mm × 2.3 mm head, 90° seat and 2.5 mm hex socket. The pin envelope uses the installed Ø2 mm hole size, 12 mm length and 0.4 mm wall. The slot, ends and socket bottom are simplified. Use the supplier drawing and physical item for incoming inspection. [BelMetric screw drawing](https://belmetric.com/content/A-PDF_Drawings/SF4X12.pdf) · [Accu pin specification](https://www.accu.co.uk/slotted-spring-pins/609080-HSP-2-12-A1)

## Inspect the interfaces

- The two replaceable inserts establish the measured opening. The end-of-travel clearance to the bearing bridge is 5.00 mm at maximum opening. A continuous travel check requires at least 4.90 mm over the entire 40 mm stroke.
- The spindle carries 61 mm of declared full thread beginning 0.5 mm from the flat tip. The moving jaw carries 16.5 mm beginning 0.75 mm inside the rear face. The installed check uses the actual selected cylindrical axes and the declared axial intervals. The STEP solids represent the nominal external diameter and the internal pilot. Smooth-envelope overlaps are expected at the spindle/nut and six screw/tap interfaces. Gauge the made threads to the specified classes. [Thread model and inspection](threads.md)
- The two nominal thrust gaps are 0.10 mm at the collar and 0.20 mm at the handwheel. A measured stack subtracts the 16.000 mm wheel socket and 12.000 mm bridge width from the 28.300 mm collar-to-spindle-end length. With three independent ±0.025 mm limits, the worst-case axial float is 0.225–0.375 mm against the 0.20–0.40 mm requirement. [Stack calculation](inspection.md)
- The Ø6.000 mm guide rods run in Ø6.12 mm moving-jaw bores. Coordinate machining of the stationary seats and the geometry checks address nominal axis alignment. Finish, contamination and elastic deflection need checks on the physical vise.

## Reproduce the independent checks

Run the qualification against a new output folder. The script expects Python with PyMuPDF for the PDF and CSV checks. Pass the Python supplied with FreeCAD to reopen the STEP geometry with its independent reader.

```powershell
python scripts/qualify-inspection-vise.py path/to/cadex.exe examples/inspection-vise.json vise-proof --freecad-python "C:/Program Files/FreeCAD 1.0/bin/python.exe"
```

The script issues and verifies both manufacturing variants, checks the text and vector leaders in all their shop sheets, and compares the ordered drawing books with those sheets. It exports closed, intermediate and full-open poses. A revision-guarded change widens the WidePart inserts by 2 mm. The independent STEP reader inspects the bench pattern, insert faces, screw and nut, rotated wheel holes, actual thrust faces and every pair of installed solids at six configurations or poses. It enumerates all eight tolerance corners from measured face spans. The negative case increases the wheel socket depth to 16.25 mm, which makes the nominal axial float 0.05 mm. The failed edit and a subsequent stale-revision attempt preserve the last accepted bytes. [Public CLI qualification](../scripts/qualify-inspection-vise.py) · [Independent STEP reader](../scripts/check-vise-step.py) · [Independent print and order check](../scripts/check-vise-prints.py)

### Measured results

The qualification used CADex 1.6.0 at source commit `29f9f1c` and FreeCAD 1.0 with OCCT 7.8.1. The six installed STEP files contained 108 deeply checked solids. Across 162 measured rings the largest centre or radius deviation from the expected geometry was 0.00000000216 mm. The moving jaw gave 16.5 mm of full-thread overlap at all sampled positions. Of 153 body pairs per installation, seven contained the expected smooth thread-envelope intersections. The other 146 pairs per installation had zero measured overlap.

With two native distance evaluations CADex certified at least 4.9999988 mm between the moving jaw and the stationary bridge throughout the stroke. The external reader reproduced 0.225–0.375 mm endplay from the actual collar, bridge and hub planes. The 16.25 mm socket control instead produced a −0.025 to +0.125 mm worst-case interval and failed the 0.20 mm lower requirement.

Both nine-page drawing books matched their individual sheets. The smallest measured distance between a spindle or nut thread label and the drawn strokes was 0.999998 mm. Both order CSVs contained six SF4X12 screws and three HSP-2-12-A1 pins. The 50 mm revised insert printed with the new IV-204-W50-H20 mark and retained the master bench hole coordinates and M8 spindle geometry.
