# Reversible tooling pallet qualification

Eight installed solids make up a removable instrument pallet. A round primary pin locates the payload in two directions. The relieved secondary pin controls rotation and allows X pitch variation. Two bronze sleeves provide replaceable wear surfaces. A pair of M4 × 12 socket screws secure the payload to the table. The asymmetric instrument hole pattern identifies the 180-degree index setting.

The ordinary mate places each register, sleeve and clamp from a measured plane and cylinder. Two cylindrical seats clock the supplier payload. The complete pallet is mounted inside a second assembly at translation [21, −17, 35] mm and rotated 23 degrees about [1, 1, 0.5]. The shop assembly sheet uses the table coordinate system. The installed STEP and captures include the outer tilt.

## Measured change

| Measurement, mm | Baseline | Revised | Revised, indexed 180° |
|---|---:|---:|---:|
| Table thickness | 14 | 18 | 18 |
| Payload thickness | 10 | 12 | 12 |
| Supplier underside in source Z | 0 | 2.25 | 2.25 |
| Payload underside above installed table underside | 14 | 18 | 18 |
| Supplier bore and nominal sleeve OD | 12 | 14 | 14 |
| Finished sleeve bore | 8.04 | 10.04 | 10.04 |
| Round/diamond register diameter across working flanks | 8 | 10 | 10 |
| Radial pin-to-sleeve clearance | 0.020 | 0.020 | 0.020 |
| Press depth / exposed pin locating length | 8 / 6 | 8 / 6 | 8 / 6 |
| Nominal M4 thread engagement | 6.5 | 4.5 | 4.5 |
| Minimum Ø10 bench head to payload clearance | 0.657 | 0.657 | 0.657 |

A guarded preview and apply substituted the actual supplier master, enlarged both native pin lands and sleeves, raised the table and advanced the sheets to revision B. The original source bytes remain embedded in the revised project. Indexing swaps the two source bore selectors and the primary origin moves from X−25 to X+25 in the supplier part. The clamping holes remain aligned in either orientation. Freshly read STEP geometry puts the three asymmetric instrument holes on opposite sides after indexing.

The payload's primary intersection in the complete assembly moved from [0.998241, −24.538878, 54.081273] to [2.110853, −25.510165, 57.798623] mm. This is a 4 mm displacement along the installed table normal [0.278153, −0.242822, 0.929338]. The independent reader confirmed the supplier coordinate shift of +2.25 mm and seating coincidence. The outer setup rotation and the placed register origin remain fixed when the payload is indexed.

## Source masters and guards

| Actual STEP master | SHA-256 |
|---|---|
| Original, embedded baseline | `8d5d99512b0557f7759ae27e1b8c1c7d10fee136eac8be7bace1af5dd170e6d4` |
| Revised thickness, bores and datum height | `def08efde1e172434aceeb1eb3e23b195db0add0aa093463edb1f440fb7f2b73` |
| Same faces, reordered shell | `92f05cda497cc5f7f576d18c7bf96b78efce1b621718709d10d092c95c7efa43` |
| One unrelated additional through hole | `51d9f155345b8d5630f3f3a85d4188c4265d6ec404e93df91b224251e11c02d3` |

The independent FreeCAD reader verified that the reordered shell has the same 17 face signatures in a different traversal order. The first face changed from a 600 mm² side to a 34.36117 mm² counterbore floor. The unrelated-hole master has 18 faces. Both replacements reproduced the baseline mounting frame exactly. The ordinary CLI imported the substitute master and applied the source change with a SHA-256 precondition.

Seven attempted edits were rejected with the document SHA-256 preserved in every case. They exercised a reversed expected plane normal, a ray landing on the exterior edge, a ray ending inside the bore, deletion of both register seats, a shaft selector on a bore, a clock vector parallel to the normal and using the primary centre again for clocking. Native regressions additionally cover an occluding plane, diameter bounds and a 5.710593-degree oblique bore. The oblique bore fails at the default angular limit. With an explicit 6-degree allowance its measured supporting line intersects the mounting plane at the expected point.

## Inspection and scope

The independent reader reopened eight solids in each installed STEP, transformed them back to the table coordinates and measured the cylindrical lands, bushing and pin axes, installed face heights, clamp counterbores, screw engagement and benchmark clearances. It re-intersected all three selector rays with the actual trimmed supplier and installed faces in each state, for eighteen independent first-hit checks. Nine CADex design checks per assembly verify zero nominal interference plus pin axes against the table and payload. Each of the three production packages passed inventory, content and manufacturing verification over 30 required files.

Six A3 sheets cover the clamped assembly and parts list, table, supplier payload, round pin, diamond pin and paired sleeves. A separate PDF reader checks sheet size, print boundaries, vector paths, part numbers and the actual revision-specific critical dimensions. Rendered sheets and the installed captures are included with the evidence. The bench holes have a 108 × 68 mm pattern. M6 bench fixings with heads up to Ø10 mm clear the payload corners. Their length depends on the customer's bench. Instrument screws depend on the attached device.

This qualifies the nominal digital geometry. The fits are specified as limits on the prints. The STEP models represent M4 major-diameter envelopes. Printed deburring, finish and press-fit limits are shop operations. Actual clamp preload, press-fit insertion force, load capacity and repeatability require physical measurements.

## Repeat

Use the example shipped in the source tree. Run the CLI qualification and independent readers into fresh output directories. The FreeCAD script uses the FreeCAD 1.0 Python interpreter. The PDF script uses PyMuPDF and Pillow. The supplier masters are included with the tests.

```text
python scripts/qualify-pallet.py PATH_TO_CADEX OUTPUT
python scripts/check-pallet-selectors.py PATH_TO_CADEX SELECTOR_OUTPUT
FREECAD_PYTHON scripts/check-pallet-step.py OUTPUT
python scripts/check-pallet-prints.py OUTPUT
cargo test --release --locked --test geometric_datums
```

For each installation, inspect `datum-payload.json`, `checks.json`, `package-check.json`, `shop-book.pdf`, `print-contact.png` and `package/models/tilted_fixture.step`. The overall results are in `independent-step.json`, `source-topology.json`, `independent-pdf.json`, and the selector run's `guards.json` and `substitutions.json`.

[Source project](../examples/tooling-pallet.json) · [Authoring guide](geometric-datums.md)
