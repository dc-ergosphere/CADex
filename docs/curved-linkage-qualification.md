# Two-pin linkage plate qualification

The editable 6 mm steel linkage uses a round pivot bore, a smaller follower bore and a through slot. Its outside follows the common external tangents of circles of radius 14 and 10 mm centred on the pin axes. The slot uses two R3 semicircles centred at one-third and two-thirds of the pin pitch. Each profile has two straight lands and four tangent junctions. Both loops use the same named-point solve. The two reamed mounting bores are separate features.

The change order moves the follower pin from 72 to 96 mm, with the pivot centre fixed. Both sets of tangent endpoints, slot centres, stock length and drawing marks follow the one parameter. A SHA-256-guarded CLI preview left the starting source intact. Applying the same command to that revision issued the revised editable file. The package and its two A3 shop sheets were generated again from the revised source.

## Measured surfaces

| Quantity | 72 mm pin pitch | 96 mm pin pitch |
|---|---:|---:|
| Outer straight length, each side | 71.888803 mm | 95.916630 mm |
| Pivot-end clockwise sweep magnitude | 186.369477° | 184.776031° |
| Follower-end clockwise sweep magnitude | 173.630523° | 175.223969° |
| Slot parallel straight length, each side | 24.000000 mm | 32.000000 mm |
| Finished material face area | 1859.985914 mm² | 2387.318850 mm² |
| STEP solid volume | 11159.915484 mm³ | 14323.913102 mm³ |
| Overall length × width × thickness | 96 × 28 × 6 mm | 120 × 28 × 6 mm |
| Bore diameters | 12 and 8 mm | 12 and 8 mm |

An independent FreeCAD 1.0 reader opened one valid solid from each delivered STEP. Each top face has four wires. The outer wire and slot each have two native circle arcs and two straight edges. The remaining wires are the bores. Following all thirty STEP edge-geometry references independently found twelve circles and eighteen lines. The exporter also uses four rational spline curves as two-dimensional face trims. The script verifies their roles in the surface-parameter representations. The reader evaluated both adjacent curve derivatives at each shared vertex. Tangents pointing away from each contact had unit-vector dot products of −1 within 3 × 10⁻¹⁰ at all sixteen junctions across the two revisions. It also measured all four exterior tangent contacts against their analytic coordinates and both slot circles against the intended half turns.

For pin pitch `P`, let `a = asin(4/P)` in radians. The common-tangent length is `L = sqrt(P² − 16)`. The larger end sweeps through `π + 2a` and the smaller through `π − 2a`. The convex outer area is `24L + [196(π + 2a) + 100(π − 2a)]/2`. Subtract `2P + 9π` for the slot and `52π` for the two bores. The independent analytic volume and STEP volume agree within 4 × 10⁻⁸ mm³ at both pitches.

## Solver and drawing checks

The 12 named points supply 24 variables. Four centre fixes supply eight scalar rows, the four arc radii supply eight rows, and the eight directed tangent joins supply sixteen rows. Both solves reached rank 24, zero free degrees of freedom and maximum component residual below 5 × 10⁻¹⁰ in three iterations. The separate 270-degree native regression checks a long clockwise arc and the positive `opposed` tangent branch.

Four attempted edits were rejected without changing the starting document's SHA-256. Removing one tangent leaves one local degree of freedom. Adding an inconsistent centre distance returns unsatisfied residuals. Swapping the first two outline edges breaks the named loop. Fixing the established contact positions and demanding the opposite tangent demonstrates the branch failure. A fifth negative uses a 100,000 mm radius with 0.1 mm chord and 1.25 × 10⁻⁸ mm sagitta. The curve is rejected at native linear resolution.

Both nine-file manufacturing packages passed integrity and manufacturing verification. The first drawing identifies the two outside radii, tangent lands, slot centres and stock thickness. The second identifies the two reaming limits, pin pitch, slot width and mounting datum. An independent PDF reader checked the two A3 pages at each pitch, the critical printed dimensions, vector content and text boundaries. Each exported page was rendered for visual review.

This is a nominal linkage profile and print benchmark. Dynamic loads, fatigue life and the permissible pin load require the actual application and verification.

## Repeat

Use fresh output directories. FreeCAD's Python interpreter provides the independent STEP reader. PyMuPDF and Pillow provide the PDF checks.

```text
python scripts/qualify-curved-linkage.py PATH_TO_CADEX OUTPUT
FREECAD_PYTHON scripts/check-curved-linkage-step.py OUTPUT
python scripts/check-curved-linkage-prints.py OUTPUT
cargo test --release --locked --test curved_sketches --test native_parts --test profile
```

Review `pitch72/project.json` and `pitch96/project.json`, the two solved sketches with tangent witness directions, each `shop-book.pdf`, and `package/models/link_plate.step`. The guarded commands, failed sketches, revision hashes, independent STEP and PDF reports are included in the evidence.

[Editable plate](../examples/curved-linkage.json) · [Pitch change](../examples/extend-curved-linkage.json) · [Curve authoring](curved-sketches.md)
