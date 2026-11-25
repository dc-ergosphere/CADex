# Verify a manufacturing package

```sh
cadex verify-package fixture-package
cadex verify-package fixture-package --manufacturing
```

The first command hashes the bytes of `design.json`, checks them against `source_revision`, and reads every file named in `manifest.json`'s SHA-256 map. It derives the expected inventory from the bundled project and checks that each required file exists and has a matching hash. This includes every model, all three formats for each declared drawing, root views, assembly BOMs, supported flat outputs and applicable structural cut schedules. CADex 1.0.0 packages predate root HTML views. Additional hashed handoff material, including source STEP or combined PDFs, receives the same byte checks. You can add unmanifested ancillary notes.

`--manufacturing` also checks documents for the installed parts of each root design. A fabricated part needs a declared shop drawing with a verified PDF. The audit reads packaged BOM CSVs, compares quantities and ordering identities with the source, and stops procurement at each purchased assembly. A separate installation of the same internal definition counts separately. A formed part needs its mapped, verified full-size cut DXF and a numeric bend and punch schedule matching the source. For an assembly with structural members, the cut CSV must give the expected quantities, sections, dimensions and saw settings. Drawing coverage applies to installed parts and standalone part roots. A modelling-only reference has no installation quantity.

The JSON result contains separate `integrity` and `manufacturing` sections. A failed check returns a nonzero exit code and retains the structured `result` in the CLI envelope. Each discrepancy includes a code, file or definition, and an explanation. The manufacturing status is `not_requested` by default or `unavailable` when the source inventory cannot be read.

Verification opens the package read-only and uses relative paths confined to its directory. Linked files, directory links and Windows reparse points are rejected. The hashes establish consistency with the supplied manifest. Authenticating the issuer requires a trusted copy or signature of the manifest. Manufacturing coverage checks the supplied documentation and schedules. Engineering review, physical process capability and geometric readback remain separate qualification activities.
