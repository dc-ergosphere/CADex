# Manual X–Y instrument positioning stage

The stage positions a small instrument over 60 × 40 mm on a level bench. One project edit extends X travel to 110 mm. The four bench holes, keeper-side datum, upper stage and instrument bolt pattern keep their original locations at the home pose. The upper mechanism has 40 mm travel in either configuration. [Editable design](../examples/xy-stage.json) · [X travel edit](../examples/extend-xy-stage.json)

## Build and issue the two configurations

Run these commands in a checkout with CADex on the executable path. Use new directories for manufacturing packages. The editable source in an issued package can be inspected directly.

```powershell
cadex validate examples/xy-stage.json
cadex view examples/xy-stage.json xy_stage
cadex check-report examples/xy-stage.json x_usable_travel
cadex package examples/xy-stage.json out/stage-X60
cadex verify-package out/stage-X60 --manufacturing
Copy-Item examples/xy-stage.json out/stage-X110.json
cadex apply out/stage-X110.json examples/extend-xy-stage.json --preview
cadex apply out/stage-X110.json examples/extend-xy-stage.json
cadex compare examples/xy-stage.json out/stage-X110.json --object xy_stage
cadex package out/stage-X110.json out/stage-X110
cadex verify-package out/stage-X110 --manufacturing
```

The installation sheet is `installation`. The order sheet `order_list` gives the quantity and mark of each installed item. Both beds have two detail sheets carrying the same shop mark with sheet indexes 1/2 and 2/2. The upper build sheet shows its keeper and screws removed along the assembly path. The supplied qualification script also produces a collated 13-page A3 PDF in assembly, procurement and machining order. Print at actual size.

The issued configurations use `y_stroke=40` and `lead=1`. Use `x_position` and `y_position` for operating poses. A change to the Y stroke or thread pitch requires new detail marks and machining specifications.

| Design item | X60 model | X110 model |
|---|---:|---:|
| Usable X × Y travel | 60 × 40 mm | 110 × 40 mm |
| Base length | 120 mm | 170 mm |
| Lower guide rods, 2 required | 115.80 mm | 165.80 mm |
| Lower feed screw overall | 137.50 mm | 187.50 mm |
| Lower continuous full thread | 95 mm | 145 mm |
| Instrument centre at home, XYZ | 30, −20, 68 mm | 30, −20, 68 mm |
| Instrument centre at maximum X/Y | 90, 20, 68 mm | 140, 20, 68 mm |
| Installed physical components | 22 | 22 |
| Upper module including its 4 fixing screws | 13 components | 13 components |

X0 is the keeper-side end of the lower bed, Y0 is its width centre and Z0 is the mounting underside. The mounting screws go through the bed at X17 and X103, Y±33, in both configurations. Support the entire underside on a flat fixture. The upper bronze instrument face has four M4 × 0.7 holes on a centred 25 × 25 mm square. Its 64 × 32 mm footprint uses the long direction across the lower rails. Limit instrument screw penetration to 10 mm. The bench screws and instrument screws depend on the mating fixtures and are installer-supplied.

## Guides, drive and axial retention

Each axis has two 10 h6 hardened ground rods, on 44 mm centres, captured in a monolithic aluminium bed. The smaller bronze guide bore is on the negative transverse side. The larger follower bore accommodates a small spacing error. Each guide supports the full 32 mm length of the carriage throughout the prescribed stroke. The bed’s 6 mm rear seats locate the rod ends. A slotted bronze keeper captures their opposite ends with nominal 0.20 mm total axial float.

The single-piece steel spindle has an external M6 × 1 right-hand thread, a front plain journal, a 4.70 mm tail journal, integral thrust shoulder and integral 28 mm handwheel. The smaller tail journal passes through the tapped carriage before it reaches its blind support. The axial shoulder is captured between the bronze keeper and a washer in the bed. Measure the supplied washer and finish its counterbore to the actual stack for 0.10–0.20 mm end float. The drawing nominal of 3.75 mm corresponds to a 2.00 mm shoulder, 1.60 mm washer and 0.15 mm float.

The opposed relief bores in each carriage leave 12 mm of active female thread. Over the entire legal stroke the full thread on the spindle extends at least 12 mm past the nut at the keeper-side extreme and 11 mm at the tail-side extreme. The guide bed retains 4 mm clearance to each end wall at its corresponding usable limit. Each rotating screw advances its nut 1.00 mm per revolution. At positive travel the screw rotates counterclockwise as viewed from its own handwheel. Each wheel has ten machined divisions, a double mark at zero and a fixed reference dot on the keeper. Read head-on. One interval represents 0.10 mm nominal movement.

The original `xy-stage` example represents mating threads at their major-diameter envelopes. Tap drill, class, runout relief and full engagement length are manufacturing requirements on the printed sheets. The bearing bronze slides directly on ground steel. The M6 nut is single-piece and unpreloaded. Reversing a handwheel picks up screw end float and thread backlash before the carriage moves.

## X60 with modeled feed threads

Use `xy-stage-threaded` to inspect the M6 × 1 flanks in an external CAD system. Both integral steel spindles and both occurrences of the bronze feed nut carry helical B-rep faces into the assembled STEP. The X screw has 95 full turns, the Y screw has 75, and each nut has 12. The project retains the two independent travel parameters, the 22 installed components, and the original drilling and assembly dimensions. The remaining M4 mounting details use the drawing's envelope representation. [Editable detailed X60](../examples/xy-stage-threaded.json) · [Author a thread feature](threads.md)

```powershell
cadex example xy-stage-threaded --output X60-detailed.json
cadex export X60-detailed.json xy_stage X60-detailed.step
cadex validate X60-detailed.json
```

| M6 × 1 nominal model (mm) | Major diameter | Pitch diameter | Minor diameter | Axial flat at major diameter |
|---|---:|---:|---:|---:|
| External screw | 5.940 | 5.2905 | 4.780 | 0.125 |
| Internal cut | 6.080 | 5.4305 | 5.000 | 0.125 |

The selected straight flanks have a 60° included angle. At aligned phase, the radial clearances are 0.070 mm at the screw crest and 0.110 mm at its root. The flat profiles and square thread terminations provide nominal assembly geometry. For manufacture, use the specified 6g external and 6H internal gauges and the shop drawing's finishing instructions. The selected diameters lie within the tabulated M6 × 1 limits. [Elesa+Ganter, ISO metric threads, standard engagement table](https://www.elesa-ganter.com/siteassets/technical/DIN13_ISO_Metric_Threads_EN.pdf)

At home, the screw starts at station 12 mm and the nut starts at station 24 mm along each axis. Their 12-pitch separation places the first deep groove of the nut over a spindle crest. The nut start phase is an expression of its start station and the screw lead. Either positive carriage movement rotates its own screw by minus one turn per millimetre about the local positive axis. A 0.25 mm movement rotates the screw by −90° and carries the same crest along the mating groove.

## Purchasing and assembly

Order eight Accu `SSCF-M4-12-A2` socket cap screws. Their 7 mm heads, 4 mm head heights, 3 mm hex sockets and 12 mm under-head lengths are represented in the model. Use four in the two keepers and four between axes. [Accu screw specification](https://www.accu.co.uk/metric-cap-head-screws/3839-SSCF-M4-12-A2)

Order two Accu `HPW-M6-V1-A2` hardened flat washers, one per spindle. Accu gives 12 mm OD, 6.4 mm ID and a thickness range of 1.4–1.8 mm. This variation is why the bed print calls for measuring the actual washer before finishing the pocket. Cut the four custom rods from hardened ground shaft stock and inspect the finished length and diameter to their respective drawings. [Accu washer specification](https://www.accu.co.uk/metric-flat-washers/415482-HPW-M6-V1-A2) · [Thomson ground shaft stock](https://www.thomsonlinear.com/downloads/bearings_guides/T-Case_Shafting_bruk.pdf)

1. Machine and inspect the guide and journal bores from the bed datum setup. Gauge the female and male M6 threads before closing the assembly. Clean the seats and apply a light film of instrument oil to the guides, nut and thrust faces.
2. Insert the rods from the keeper end, through the oriented carriage and into the blind tail seats. Slide the washer over the spindle tail. Wind the spindle through the carrier and locate the tail. Lower the slotted keeper over the neck and fit its two screws. Check end float with a dial indicator while alternating axial hand pressure.
3. Mount the lower bed to a flat fixture. Fix the upper bed to the lower carriage through its floor counterbores. The recessed screw heads sit below the floor. If the upper carriage is in place, move it between endpoints to expose opposing screw rows. Set squareness with an indicator and square, tighten incrementally, then recheck.
4. Align the nominal zero using a 4.00 mm spacer between the carriage and the inner face of the keeper-end wall. Mark zero and maximum usable travel on the bed and carriage. Record the dial division at mechanical home, which depends on the angular start of the mating threads. Use it as the reference for turn counts. Check the entire X and Y motion. Approach a final instrument coordinate from the same direction.

## Operating and commissioning limits

Use as a horizontal, manually adjusted, indoor bench demonstrator. The design target is a centred 0.25 kg instrument fitting within the upper carriage footprint. The assembled lower carriage and upper mechanism contribute approximately 1.33 kg before payload. For an initial stiffness estimate, two simply supported 10 mm steel rods over the extended 150 mm free span carrying the combined weight equally at midspan give about 0.006 mm elastic deflection using E = 200 GPa. This estimate omits fit clearance, joint compliance and cutting tolerances.

Before optical service, test the assembled unit under the intended payload. Measure smooth hand travel to all four corners, spindle end float of 0.10–0.20 mm and orthogonality within 0.05 mm over 40 mm. Using a dial indicator, record reversal loss and same-direction return error at both ends and mid-travel. Qualify them against the instrument’s actual alignment requirement. The CAD tests establish nominal geometry. Rated payload, measured repeatability, wear life and calibrated positioning accuracy require physical tests.

## Qualification

The PowerShell driver snapshots the source, builds both packages, verifies their manufacturing coverage, issues both drawing books, captures the assemblies and exports eight corner STEP files through the public CLI. It also records a revision comparison and three rejected edit previews. The optional FreeCAD Python argument runs a second STEP reader over the packaged definitions and corner exports. The Rust test measures actual finished cylinder spans, spindle phase, guide support, bolt patterns and travel limits. [Public CLI qualification](../scripts/qualify-xy-stage.ps1) · [FreeCAD reader](../scripts/check-xy-stage-step.py) · [Rust regression](../tests/xy_stage.rs)

```powershell
./scripts/qualify-xy-stage.ps1 -Output out/stage-qualification -Cadex cadex -FreeCADPython "C:/Program Files/FreeCAD 1.0/bin/python.exe"
cargo test --release --test xy_stage
```

The nominal model checks rail and spindle coaxiality, X/Y perpendicularity, both ends of the threaded working land, rail length, total mass and component interference. Continuous clearance requirements certify each real slider against its own bed across the complete stroke with a 1.5 mm minimum. The observed running gap under the carriage is 2.0 mm. Independent pairs of endpoints place the complete instrument at all eight corners across the two configurations.

The negative cases overdrive X by 0.1 mm, shorten the nut to 6 mm and remove 1 mm of rear rail seat depth. These respectively fail the joint limit, finished-thread cylinder selection and finished rod length. A separate Rust case tilts the upper module to 89 degrees and measures the resulting squareness error.

| Measured result | X60 | X110 |
|---|---:|---:|
| Nominal assembly mass from component volumes and material densities | 1.8785 kg | 2.0144 kg |
| X moving-carriage/bed certified lower gap bound | 1.5312 mm, 65 evaluations | 1.5703 mm, 129 evaluations |
| Y moving-carriage/bed certified lower gap bound | 1.6875 mm, 65 evaluations | 1.6875 mm, 65 evaluations |
| FreeCAD root STEP solid volume | 339,187.322 mm³ | 371,855.020 mm³ |
| Home assembly bounds, XYZ extent | 142 × 122 × 69 mm | 192 × 122 × 69 mm |
| Hash-verified manufacturing files | 57 | 57 |

FreeCAD 1.0.0 using OCCT 7.8.1 reopened all 13 packaged model definitions per configuration. The root volume agreed with the sum of the separately read component volumes multiplied by installed quantities to within 0.001 mm³. Readback checked the upper M4 hole centres on the actual 68 mm-high instrument face. The bench mounting and upper module geometry carried through the X revision. The 13-page books were also checked for A3 page size, printed shop marks and legible vector linework. To inspect the delivered PDF with Poppler, run `pdfinfo out/stage-qualification/X110-shop-book.pdf` and `pdftoppm -r 100 -png out/stage-qualification/X110-shop-book.pdf out/stage-qualification/print`.
