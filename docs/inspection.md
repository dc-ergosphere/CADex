# Design tree and authoring catalog

`cadex tree PROJECT` rebuilds the project and returns a JSON report with format `cadex-tree/1` under the CLI envelope's `result` key. Give it a part or assembly ID to select one entry in `objects`. Object IDs are the keys of that map. The project-wide `roots` array lists the definitions with no consuming part or assembly. A cutting tool used as a linked solid is a dependency even if it has no physical occurrence.

```sh
cadex tree examples/fixture.json check_disc
cadex tree examples/fixture.json inspection_fixture
cadex catalog
```

Each object has these fields.

| Field | Meaning |
|---|---|
| `parameters` | Effective numeric scope after evaluating project and local definitions. The report also carries the project scope at the top level. |
| `parameter_definitions` | Authored expressions and numbers in that scope, before evaluation. |
| `datums` | Named frames in definition space. All definitions also expose the implicit identity frame `origin`. |
| `dependencies`, `used_by` | Direct object references upstream and downstream. References can come from a part's `source.ref`, a `linked_solid` feature, or an assembly instance. |
| `impact` | Transitive downstream object IDs, plus drawings and checks targeting this object or its downstream consumers. Use the IDs to select outputs for review after an edit. |

A part's `features` array follows rebuild order, numbered from 1. A feature may use the result of the previous feature, a pattern or mirror seed, or geometry linked from another part. These links appear under `previous_feature`, `source_feature`, and `source_part`. A STEP-based part lists its geometry asset SHA-256 and zero-based solid index. Original product labels appear under `step_product_name`. The imported root's `step_import` records the original file hash, hierarchy handling and any fallback reason. Material-bearing parts include their `material_id`.

An assembly lists every nested `occurrence`, including intermediate subassemblies. Paths use authored instance IDs separated by slashes. Each entry's row-major `world_transform` maps the referenced definition into the inspected assembly's coordinate system. `occurrence_count` includes the intermediate assemblies, `leaf_count` counts installed parts, and `bom` groups installed quantities by ordering definition. A purchased assembly contributes one item per occurrence. The geometric occurrence paths and leaf count include its internals. Workholding, cutters, and reference stock appear in a BOM only when explicitly installed as instances.

For the bundled fixture, changing `check_disc` can affect the `loaded_nest` subassembly, the `inspection_fixture` assembly, and the disc and installation sheets. A dependency report identifies what could change. Run an edit with `apply --preview` to rebuild a proposed revision and evaluate its checks and drawing layouts.

`cadex catalog` returns `cadex-authoring/1` with the runtime input allowlists and executable examples for all batch edits and part features. Each `inputs` list gives accepted top-level field names, including optional fields. Read the bundled authoring guides for dimensions, units and nested field formats.

- For an edit, start with `example_project` and send `[entry.example]` to `apply`. Each edit example uses a fresh copy of the project.
- For a feature, add a part to `example_project`. Give its `features` array the preceding operations at `feature_contexts[entry.context]`, then append `entry.example`. The examples use these supporting features for machining, finishing and pattern operations.
## Scalar design checks

Use `expected` with an optional nonnegative `tolerance` for a nominal dimension. The default tolerance is 0.000001 in the metric's units. For a limit, supply an inclusive `minimum`, `maximum`, or both. A check uses one comparison form. Numeric requirements may use `{"expr":"roller_face"}` syntax to follow the checked part's or assembly's evaluated parameters, including project parameters.

```json
[
  {"id":"roller_width","ref":"roller","metric":"z_mm","expected":{"expr":"roller_face"},"tolerance":0.01},
  {"id":"return_gap","ref":"conveyor","metric":"clearance_mm","first":"return_belt","second":"tray","minimum":1.5},
  {"id":"weight_budget","ref":"conveyor","metric":"mass_kg","maximum":25}
]
```

`cadex check-report PROJECT ID` evaluates the named requirement and returns the actual measurement, resolved requirements and a `passed` or `failed` status. For `clearance_mm` it also gives the occurrence paths, closest points on the solids and intersection volume at the authored pose. Validation, edit previews and manufacturing packages enforce these requirements. Their failure envelopes include the evaluated record under `check`. For clearance over a slider's full travel, see `cadex guide assemblies`.
