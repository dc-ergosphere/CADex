# Water-loop fixture qualification

Increasing the stand pitch from 240 to 300 mm adds 60 mm of straight stock to each of two formed tubes. The 8 mm OD, 1 mm wall, five 16 mm centreline-radius bends, lower manifold, hose connections and 80 mm port rise carry through the change. The raised header, closure plug and its two mounting bolts translate by 60 mm. The base plate's finished length increases from 304 to 364 mm.

| Route | Blank at 240 mm pitch | Blank at 300 mm pitch | Straight at 300 | Circular arcs | Interplane rolls, degrees |
|---|---:|---:|---:|---:|---|
| Supply | 397.663706 mm | 457.663706 mm | 332 mm | 125.663706 mm | 0, −90, −90, +90, +180 |
| Return | 375.367688 mm | 435.367688 mm | 320 mm | 115.367688 mm | 0, +90, +90, −90, +180 |

The supply has five 90° bends. On return, the inclined run has a 56 mm lateral component and a 42 mm rise over 70 mm. It turns into the vertical through acos(0.6), giving a 53.130102° bend with 8 mm tangent setback. The other four return bends have 16 mm setbacks. The independent calculation sums the trimmed straights and circular arc lengths. The cut list and individual CSV setup agreed with the hand calculation at every tangent and bend.

FreeCAD 1.0.0 reopened all nine STEP files at each pitch and ran its Boolean geometry check on every solid. Each installed assembly contains 12 solids. Each tube has 12 cylindrical faces, ten toroidal faces and two open annular ends. The measured volumes divided by the 7π mm² annular area recover the expected cut lengths within 0.0000001 mm. The two trimmed tangent circles of every exterior torus coincide with the independently constructed entry and exit stations. The oriented bend normals reproduce the signed roll schedule.

All four tube sockets have 12.00 mm of axial insertion and 0.05 mm nominal radial solder gap. All four installed offset and angle comparisons measured zero. The two tubes have 28.00 mm minimum surface clearance and at least 26.00 mm above the base. The independent solid reader found all four bench holes and four manifold screw seats at their drawn centres. Sixty-nine points through the hose tail, manifold ports and transverse header passage were clear of solid material. Three controls intercepted the wetted body or closure plug where expected. The hydraulic rating and the actual forming and joining process remain shop qualification items.

Both 44-file manufacturing packages passed inventory, hash and source-based schedule verification. Each nine-page A3 book matched the individual PDF sheets at 96 dpi. The print review covered the end-plane and rise dimensions, beaded hose-tail machining stations, socket section views, order balloons and assembly notes. The revised drawings retain the 36 mm port pitch and identify the 300 mm configuration. The smallest printed type is 7.94 pt.

The guarded 300 mm edit started from source SHA-256 `7041fde1d7f7030c0e644073955e9974f369a39ede3e3db647379211e3a95f2a` and issued `7d499aaadedc88f5aab87453a22b38ef75319c9c18edc5209c98ee16bf5878fa`. A separate 145 mm pitch edit failed because the fourth-to-fifth station distance was too short for the adjoining bends. The rejected operation preserved every baseline byte. Regressions also exercise duplicate stations, reversals, undersized radii, coplanar S-bends and clearance at skew crossings. Two passes whose centrelines are 7 mm or 8 mm apart fail with 8 mm OD stock. A 0.1 mm surface gap passes.

## Reproduce

Run the following in the repository root. Supply the actual FreeCAD Python path and a new output directory. The ordinary Python environment needs PyMuPDF. The script runs the public CLI, saves each JSON response, renders the revised pages, reads both packages with FreeCAD and checks every bend CSV. [Qualification script](../scripts/qualify-water-loop.py) · [Fixture source](../examples/water-loop.json) · [Authoring and roll conventions](tube-routing.md)

```powershell
cargo build --locked --release
python scripts/qualify-water-loop.py --cadex target/release/cadex.exe --freecad-python "C:/Program Files/FreeCAD 1.0/bin/python.exe" --out out/water-loop-proof
cargo test --release --locked --test tube_routing --test fabrication --test package_verify --test design_tree --test cli --test kernel_integrity --test native_parts
```

Open `water-loop-300.pdf` and `kit-300/views/water_loop.html`. The corresponding assembly STEP is `kit-300/models/water_loop.step`. Read `step-measurements-300.json`, `bends-300.json`, `routing-300.csv` and `print-check-300.json` for the independent measurements, installed bend frames, tabular setup and printed-page checks.
