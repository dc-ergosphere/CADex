# Rotary index fixture qualification

The blade clears its fixed stop over the operating sector of −50° to +45° with a certified nominal lower bound of 4.120490 mm. Extending the same joint to +170° produces a 122.316646 mm³ interference at +87.5°. Five equally spaced positions across that wider sector each exceed the 1 mm requirement.

## Fixture and coordinates

The example installs two copies of a bench indexing fixture. Each has a machined T-track, a lockable sliding carriage, a blade and grip that rotate on the carriage pivot, a retained washer and a press-fit stop. The slide is set to 42 mm. A 5.98 mm shoulder runs in the blade's 6.06 mm bore with 0.10 mm nominal axial clearance. The grip is a separate instance mated to the blade's moving assembly. RI-100 gives assembly, setting and retention details. RI-101 through RI-108 cover the eight installed part definitions.

The active station is translated by (31, −24, 42) mm and rotated 31° about (1, −2, 3). The second station is translated by (220, 45, 10) mm and rotated −35° about Z. Both start at +7.5°. The nested blade assembly also uses a source datum with an offset origin and a local −Y axis. In the fixture frame the measured active pivot is (62.974326, 5.119599, 77.421624) mm and its positive rotation axis is (−0.244692, −0.198864, 0.948988).

## Public CLI results

| Installed leaves | Unwrapped sector | Evaluations | Outcome | Continuous lower bound | Closest measured gap |
|---|---:|---:|---|---:|---:|
| Active blade and stop | −50° to +45° | 5 | Certified | 4.120490 mm | 8.970563 mm at +45° |
| Active blade and stop | −50° to +170° | 8 | Failed | 0 mm | 0 mm at +87.5° |
| Active blade and stop, budget 2 | −50° to +45° | 2 | Indeterminate | 0 mm | 8.970563 mm at +45° |
| Active grip and the other station's blade | −50° to +170° | 2 | Certified | 138.326958 mm | 184.053910 mm at −50° |

Revision-guarded edits attempting the failed and indeterminate changes both exited nonzero. The archived project retained SHA-256 `0c018011beb2fb50b873ec54208b5a5e75135a4c893a1dfaa57a90fc7c0c854e` after both attempts. The accepted project passed the public manufacturing audit with 43 verified files.

## Independent geometry and print measurements

FreeCAD opened 13 distinct STEP assemblies containing 16 valid solids each. The reader identified both blades by their 6.06 mm pivot bore and checked the separate 3 mm tapped-bore axis to recover their angular positions. It identified the active grip and the fixed 8 mm stop by their actual cylindrical surfaces. The second blade remained at +7.5° through all 13 active poses.

The blade blank spans −5 to +32 mm along its local X and −4 to +4 mm along Y. The stop centre lies 24 mm from the pivot and its radius is 4 mm. Blade and stop overlap axially by 3 mm. In blade coordinates at angle θ, the stop centre is `u = 24 sin θ`, `v = 24 cos θ`. Clamping u and v to the blank's X and Y intervals gives its nearest rectangular boundary or interior point (p, q). The predicted gap is `max(0, hypot(u−p, v−q) − 4)`. The two blade holes lie clear of the determining boundary in the separated test poses. The STEP reader measured the trimmed geometry independently and reproduced the prediction at all 13 positions.

| Five equally spaced angles | −50° | +5° | +60° | +115° | +170° |
|---|---:|---:|---:|---:|---:|
| STEP gap, mm | 13.599265 | 15.908673 | 4.000000 | 2.142838 | 15.635386 |

At +87.5° the independently computed Boolean common measured 122.316646 mm³. The reported world witness (48.158930, 27.498582, 81.452393) mm lay on both intersecting trimmed boundaries. Over every reported witness, the largest distance from a witness to its independent trimmed surface was below 0.000001 mm.

The blade has a physical maximum radius of 32.249031 mm. Its enclosing-box radius after installation and allowance was 36.422671 mm. For the grip those values were 31.000000 and 35.205147 mm. The reader recomputed all interval bounds from the STEP distances and reported radius and margin, including the budget-limited case. The operating check used a 0.000001200005 mm distance allowance.

The nine-page PDF was independently rendered and inspected at A3 landscape. Each page contained its RI drawing number, vector geometry and text. The reader also checked the operating-sector, slide-setting, pivot-fit and grip-bore callouts. The archived `station.png` and `print-review.png` show the assembly and the nine issued pages.

## Repeat the qualification

Run from the repository root with a release CADex binary. Supply a fresh output directory for each qualification. Use Python with FreeCAD and Part for the STEP audit, and Python with PyMuPDF and Pillow for the drawing audit.

```sh
python scripts/qualify-rotary-index.py path/to/cadex issued
/path/to/FreeCAD/bin/python scripts/check-rotary-index-step.py issued
python scripts/check-rotary-index-prints.py issued
cargo test --release --locked --test rotary_clearance --test travel_clearance --test workspace_clearance
```

The production package and operating check stay at the approved pose. The separate `poses` directory contains editable inspection projects and STEP exports for every measurement. Those projects use an independent copy of the active station with checks removed so an overlapping pose can be exported. Each exported assembly still contains all 16 solids. The archive includes the export hashes, structured check reports, both guarded refusals and both independent audits.

The certificates cover the two specified pairs, each with the carriage locked and all other joint coordinates fixed. A physical unit also needs its slide setting, fits, assembly and process tolerances checked. The fixture example establishes nominal motion and clearance. It supplies no rated working load or swept whole-assembly certificate.

[Method and schema](rotary-clearance.md) · [Editable fixture](../examples/rotary-index-fixture.json)
