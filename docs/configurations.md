# Named design configurations

Use a configuration when several catalogue sizes share the same feature definitions and shop drawings. Store configurations with the editable master. Each names the global parameters it overrides. Any unchanged definitions retain their original expressions. The base design is available to ordinary commands at all times.

```json
"configurations": {
  "W100": {"parameters": {"belt_width": 100}},
  "W150": {"extends": "W100", "parameters": {"belt_width": 150}}
}
```

An optional `extends` names one parent in the same master. The child wins when both define a parameter. Expressions resolve against the final set of definitions for that variant, so a derived pulley length follows the configured belt width. Unknown master parameters and cyclic parameter or parent relationships produce diagnostics. Configuration names follow the same portable identifier rules as parts. Each must also be distinct when compared without case.

## Inspect and issue a family

```powershell
Copy-Item examples/conveyor.json conveyor-master.json
cadex apply conveyor-master.json examples/conveyor-family.json
cadex configurations conveyor-master.json --validate
cadex compare-configurations conveyor-master.json W100 W150 --object conveyor
cadex configure conveyor-master.json W150 wide.json
cadex package-family conveyor-master.json shop-family --manufacturing
cadex verify-family shop-family --manufacturing
```

`configurations` reports the inheritance order, effective overrides and resolved global values for each size. `--validate` rebuilds and checks every configured design and drawing. `configure` validates one size before writing it to a new editable project. You can revise that file or use it directly with `view`, `capture`, `export`, `compare` and `drawing-book`. `configure` and `package-family` take an optional `--expect` master SHA-256 to select the revision used for the operation.

The family folder includes the original bytes in `family.json`, a `register.json` and a complete CADex package for each size under `variants/NAME`. Each package includes its own standalone `design.json`. The register records which master and parameter values produced each member, its project SHA-256 and its package manifest SHA-256. Issuing the family stages every variant before publishing the destination. A failed variant leaves the destination available for a corrected retry.

`compare-configurations` uses the same geometry, placement, procurement and drawing comparison as `compare`. Both members resolve from the master revision recorded in the report.

`verify-family` reconstructs the configured project bytes from the bundled master, verifies every member against its registered digest and runs the existing package inventory checks. `--manufacturing` adds drawing, buying and fabrication coverage for each variant. You can also run `verify-package` on any individual member. [Package verification](verification.md)

Use `configuration.put` and `configuration.remove` in ordinary guarded edit batches. Part-local parameters can refer to a configurable global parameter through an expression. The supplied conveyor and XY stage revision batches provide working examples. [Conveyor widths](../examples/conveyor-family.json) · [Stage travels](../examples/xy-stage-family.json)
