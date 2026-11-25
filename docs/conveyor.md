# Benchtop conveyor

The conveyor is an editable, millimetre-based CADex project. It has two rollers, four bearing pedestals, a bolt-adjusted take-up, a welded frame, a folded return tray and a gearmotor with a pinned coupling. Its 21 drawing sheets cover the installed arrangement, subassemblies, machined parts, weldment, folded blank and belt specification. [Editable project](../examples/conveyor.json)

## Inspect and revise

```powershell
$cadex = ".\target\release\cadex.exe"
& $cadex view examples/conveyor.json conveyor
& $cadex tree examples/conveyor.json mechanism
& $cadex check-report examples/conveyor.json roller_spacing
& $cadex check-report examples/conveyor.json takeup_slot_LA
& $cadex bom examples/conveyor.json conveyor
& $cadex flat examples/conveyor.json return_tray fold
```

The global `belt_width` drives belt stock, roller faces, shaft shoulders, far-side bearing locations, rail separation, cross ties and tray width. A width change keeps the drive-side roller face at Y = 0. The motor, coupling and mounting holes keep their coordinates. The roller centre distance remains 300 mm with the tail at mid travel. The belt model represents this installation pose. To inspect a different take-up setting, use the `mechanism` assembly and its local `takeup_position` parameter.

| Dimension | 100 mm belt | 150 mm belt |
| --- | ---: | ---: |
| Roller face | 120 mm | 170 mm |
| Far bearing centre, measured from the fixed-side roller face | 129 mm | 179 mm |
| Cross-tie cut length | 124 mm | 174 mm |
| Return tray width | 122 mm | 172 mm |
| Take-up travel | 8 mm | 8 mm |
| Inner belt path at mid travel | 725.664 mm | 725.664 mm |

To revise a working copy, submit a `parameter.set` operation through `apply --preview`, then commit with the inspected source revision. Width-specific drawing numbers carry the configuration. For example, the cross-tie detail, weldment parts list and tube cut list identify a 174 mm cross tie as **CV-302-W150**. The shared side rail keeps mark **CV-301**.

The four `takeup_slot_*` checks measure each moving clamp screw against its installed side rail throughout the 0–8 mm slide. The housing checks compare the machined journal and counterbore axes at both ends of each shaft. `roller_parallelism` and `roller_spacing` measure the two rollers in the installed assembly. [Inspection commands](inspection.md)

## Fabrication and ordering

Use `cadex package PROJECT NEW_DIRECTORY` to regenerate the shop files. CV-100 identifies the assembly sequence. CV-201 through CV-211 detail the pedestals, rollers and shafts. CV-300 through CV-303 cover the weldment and drilled tube stock. CV-400 through CV-402 specify the tray, blank and belt. CV-500 through CV-504 cover the drive installation, machined adapter, coupling, crush sleeves and shaft interface. The package includes the full-size tray DXF, bend schedule and tube cut list. Printed drawing dimensions are in millimetres.

The purchasing BOM counts four SKF 6001-2RSH sealed bearings and one Pololu 4743 gearmotor. The gearmotor has two modeled solids so its output shaft and case can be measured separately. `bom --physical` counts these individual leaves. Sheets give nominal bearing and journal dimensions and separate machining limits. The motor mounting plane sits at Y = −62 mm, with the output shaft on the drive roller axis at Z = 49 mm. The adapter accounts for the 6.5 mm pilot projection in the supplier's 50/70-ratio STEP model. [SKF bearing](https://www.skf.com/group/products/rolling-bearings/ball-bearings/deep-groove-ball-bearings/productid-6001-2RSH) · [Pololu motor](https://www.pololu.com/product/4743) · [Manufacturer interface drawing](https://www.pololu.com/file/0J1735/37d-metal-gearmotors-dimension-diagram.pdf) · [Motor STEP archive](https://www.pololu.com/file/0J1868/37d-gearmotor-3d-models.zip)

The installed solid describes a 2 mm belt over Ø40 mm rollers. Belt compound, free length, splice, pretension and minimum pulley diameter require application and supplier data. Load rating, motor duty, wiring and guarding for powered operation remain open engineering items. CAD clearance and dimensional checks describe the nominal geometry. Bearing fit and shaft end play also require inspection on the manufactured assembly.
