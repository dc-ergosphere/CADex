# First-article inspection records

`cadex inspection-form PROJECT DRAWING NEW_DIRECTORY` issues a blank inspection PDF, the corresponding shop print, a CSV readings template and the exact project snapshot in `design.json`. The form identifies the drawing number, printed revision and SHA-256 of the source bytes. Use a new directory for each issue. Both PDFs are vector documents.

## Attach a characteristic to a dimension

An entry in a drawing's `dimensions`, `radial_dimensions` or `angular_dimensions` array can carry an `inspection` object. Its ID must be unique on the sheet. Give it a description, signed lower and upper deviations and, optionally, a measurement method. Numeric expressions may drive the deviations. The same values print beside the controlled dimension and set its inspection limits. A tagged dimension with a separate free-text tolerance or fit gives an error. General title-block tolerances remain applicable to other dimensions.

```json
{
  "view": "top", "kind": "diameter",
  "center": [12, 10], "anchor": [14.5, 10], "offset_mm": [10, -10],
  "inspection": {
    "id": "C3", "description": "Entry diameter of the through pilot",
    "lower_deviation": 0, "upper_deviation": 0.04,
    "method": "Three-point bore micrometer"
  }
}
```

This characteristic prints as `Ø5.00 +0.04/+0 [C3]` at two decimal places. Its inclusive limits are 5.00 and 5.04 mm. The nominal uses the precision printed on the shop drawing. The JSON report also includes the resolved value before rounding.

| Nominal source | Interpretation |
| --- | --- |
| Native cylindrical face | A unique analytical CAD cylinder supplies the radius or diameter associated with the projected center and rim witness. |
| Drawing projection | A linear dimension measures the indicated axis between snapped drawing witnesses. An angular dimension measures the included angle between two snapped projected rays. These values describe the named orthographic, section or detail view. |

Linear and radial values use mm. Angular values use degrees. Geometry and drawing values establish the nominal. The measured reading field stays blank until an inspector or an instrument supplies it.

## Enter and check readings

Copy `readings.csv` for each article. Enter the article or serial number and inspector in the `form` row. Fill the `reading` cell of each `characteristic` row with one finite decimal in its assigned unit. Preserve the other cells. CSV quoting supports punctuation in descriptions, methods and identities. The form row distinguishes an empty set of observations from a record with unknown provenance.

```sh
cadex inspection-report issued/design.json inspection_detail article-001.csv
```

The report identifies the submitted CSV bytes by SHA-256 and lists each ID's source, nominal, inclusive limits, raw reading text and disposition. A blank reading or omitted characteristic is missing. Readings below or above a limit are reported separately from missing observations. The comparison uses the supplied decimal text, including digits beyond the precision of a JSON floating-point number. The report preserves that text in `reading_text`. Completed records within every limit return exit code zero. Missing readings, excursions, stale source revisions, changed limits, duplicate IDs and invalid numeric inputs return a nonzero exit. A stale form can be checked against its own issued snapshot.

## Drill-block example

Apply the example batch to a copy of the drill block to add sheet DB-103. It identifies the overall body width, body thickness, pilot diameter, register radius and projected datum corner angle. [Inspection edit batch](../examples/drill-inspection.json) · [Drill-block project](../examples/drill-block.json)

```powershell
Copy-Item examples/drill-block.json shop-block.json
cadex apply shop-block.json examples/drill-inspection.json
cadex inspection-form shop-block.json inspection_detail issued-A
cadex inspection-report issued-A/design.json inspection_detail examples/drill-inspection-synthetic-A.csv
Copy-Item issued-A/readings.csv article-001.csv
# Enter observed readings in article-001.csv.
cadex inspection-report issued-A/design.json inspection_detail article-001.csv
```

The qualification script exercises a new width of 82 mm, a 5.5 mm pilot and a tighter upper pilot deviation. It issues print revision B, checks the printed PDF cells using PyMuPDF and repeats the comparisons with Python decimal arithmetic. It also reads the pilot and register radii directly from the STEP cylinder and placement entities. The supplied revision-A example record and the revision-B synthetic records contain invented readings. [Revision-A synthetic record](../examples/drill-inspection-synthetic-A.csv) It includes stale, missing, edited-limit, high and low controls. [Qualification script](../scripts/qualify-first-article.py)

```sh
python scripts/qualify-first-article.py --exe PATH/TO/cadex --out NEW_DIRECTORY
```
