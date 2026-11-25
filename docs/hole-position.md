# Inspect hole center positions

`cadex hole-position` compares supplied center observations with the finished bore centers measured by a project’s planar machining setup. An operator can supply XY in the setup frame or XYZ in an independently measured instrument frame. The report gives the signed X and Y offsets, diametrical position, allowed diameter, remaining margin and result for each selected hole. All lengths are in millimetres.

## Issue the requirement

Add the following object to an existing `hole_setups` definition.

```json
"position_inspection": {
  "diametrical_limit_mm": 0.20,
  "holes": ["H1", "H2", "H3", "H4"]
}
```

Use the labels in `cadex hole-map PROJECT SETUP`. The selection must contain unique, fully recognized bores with a cylindrical stage. Blind and stepped bores may qualify if the setup resolves their coaxial stages. The machine setup defines the selected trimmed face, physical zero, positive X and outward normal. Y is normal crossed with X. The shop setup PDF marks the selected table rows with an asterisk and prints the numerical diametrical limit. The setup CSV carries the machine coordinates to nine fractional places. Labels follow geometric order and can change when the design changes.

The bundled drill block has an installed part tilted 30° about Y. The following commands issue that setup and evaluate a complete **simulated** four-hole record. Run them from the repository or unpacked example set. The overlay is an edit batch, so apply it to a copy.

```powershell
Copy-Item examples/drill-block.json block.json
cadex apply block.json examples/drill-position.json
cadex hole-map block.json installed_setup --pdf installed.pdf --csv installed.csv
cadex hole-position block.json installed_setup --template blank.csv --coordinates measured-xyz
cadex hole-position block.json installed_setup --readings examples/drill-position-simulated.csv --plot deviations.svg
```

The template leaves readings and measured frame values blank. The accompanying simulated CSV is bound to the exact resulting project bytes. Supply a new file name for each template or plot. Running the command with just the project and setup returns its plan, occurrence path, nominal XY, installed native centers and bore axes.

## Supply a record

Preserve the issued `form`, `setup_origin`, `setup_x_direction` and `setup_normal` rows, all identity columns, and the nominal and limit cells on hole rows. Enter article and inspector identifiers on the form row. Record coordinates in the `x`, `y`, `z` columns. Blanks mean unavailable. The command accepts reordered rows and columns.

| Template option | Inputs |
| --- | --- |
| `--coordinates setup-xy` (default) | For each bore, enter X and Y already measured in the issued machine datum. Leave Z empty. |
| `--coordinates measured-xyz` | For each bore, enter a measured XYZ center in one instrument frame. Also enter the independently acquired physical datum origin, positive X direction and outward normal. |

In `measured-xyz` mode, `datum_origin` is a point in instrument millimetres. `datum_x_direction` and `datum_normal` are **vectors** expressed along the instrument axes. When a pair of points establishes a direction, enter their difference. CADex normalizes the supplied normal, projects and normalizes positive X in its plane, and constructs Y by the right-hand rule. The program subtracts the measured origin before projecting each center onto these axes. Acquire the datum independently of the hole pattern. Reversed directions define a different registration. A zero vector or near-parallel X and normal cannot establish a frame. The report includes the supplied and normalized directions and the signed height of each center above the plane.

## Interpret the result

For measured offsets `dx = observed_x − nominal_x` and `dy = observed_y − nominal_y`, the diametrical position is `2 × sqrt(dx² + dy²)`. It passes when it is less than or equal to the authored diametrical limit. The plot shows each observed offset and a tolerance circle with **radius equal to half the limit**. All tiles share a scale. Unknown and duplicate hole readings, an altered issued frame or limit, and mixed or stale identities reject the record. An absent or partial center produces a missing result. Missing or out-of-tolerance holes produce a nonzero exit status with the available per-hole evidence.

The source SHA-256 covers the exact project bytes. Each row binds that identity to a setup number, setup ID, model subject and occurrence path. The report also identifies the exact reading file by SHA-256. Reissue the template after changing the project. Nominal machine coordinates match the setup CSV, which carries nine decimal places. Observations retain all supplied decimal digits. The inclusive decision compares squared offsets using rational arithmetic, including the square roots that normalize supplied instrument directions. The registered coordinates, heights and lengths in the JSON are floating-point summaries. `limit_relation` distinguishes inside, exactly on the limit and outside, including cases where a displayed length rounds to the boundary.

This check evaluates a single reported center projected into a fixed plane per hole. The inspection procedure must define the section or center extraction method and establish the physical datum. The signed height is provided for review. Bore-axis tilt or straightness, material-condition modifiers, datum mobility, projected tolerance zones, composite patterns and metrological uncertainty require additional controls. The demonstration uses synthetic coordinates and supplies no physical acceptance evidence.

To repeat the independent arithmetic, plot and shop-PDF readback checks, use Python with PyMuPDF installed. Choose a new destination directory.

```powershell
python scripts/qualify-hole-position.py --cadex path/to/cadex.exe --out position-proof
```
