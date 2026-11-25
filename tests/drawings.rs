use cadex::{drawings::export_drawing, kernel::Shape};
use cadrum::{DVec3, Solid};
use serde_json::{Value, json};

fn drilled_plate() -> Shape {
    let stock = Solid::cube(DVec3::new(20., 10., 7.), DVec3::new(120., 70., 15.));
    let drill = Solid::cylinder(3.3, DVec3::Z * 10.).translate(DVec3::new(30., 20., 6.));
    Shape((&stock - &drill).build_vec().unwrap())
}

fn spec() -> Value {
    json!({
        "id":"ME-101", "ref":"plate", "title":"Fixture & locating plate", "material":"Al 6061-T6",
        "revision":"C", "finish":"Deburr edges", "tolerance":"±0.1 mm", "paper":"A3", "scale":1,
        "bore_table":true,
        "notes":["Locate bore centre 10 mm from left and front faces."],
        "callouts":[{"view":"top","anchor":[33.3,20],"offset_mm":[12,-8],"text":"Ø6.60 THRU"}],
        "dimensions":[{"view":"front","axis":"x","from":[20,7],"to":[120,7],"at":0,"tolerance":"±0.2"}]
    })
}

#[test]
fn measured_shifted_plate_produces_scaled_pdf_and_svg() {
    let dir = tempfile::tempdir().unwrap();
    let shape = drilled_plate();
    let spec = spec();
    let path = dir.path().join("plate.svg");
    export_drawing(&shape, &spec, &path).unwrap();
    let s = std::fs::read_to_string(path).unwrap();
    for expected in [
        "420mm",
        "297mm",
        "Fixture &amp; locating plate",
        "100.00",
        "60.00",
        "8.00",
        "100.00 ±0.2",
        "Ø6.60 THRU",
        "Third-angle",
        "stroke-dasharray",
        "AXIS-ALIGNED BORE SEGMENTS",
        ">6.60</text>",
        ">10.00</text>",
    ] {
        assert!(s.contains(expected), "{expected}");
    }
    let path = dir.path().join("plate.pdf");
    export_drawing(&shape, &spec, &path).unwrap();
    let pdf = std::fs::read_to_string(path).unwrap();
    assert!(pdf.starts_with("%PDF-1.4"));
    assert!(pdf.contains("/MediaBox [0 0 1190.55118 841.88976]"));
    assert!(pdf.contains("\\3306.60 THRU"));
    let (body, tail) = pdf.rsplit_once("startxref\n").unwrap();
    let start = tail.lines().next().unwrap().parse::<usize>().unwrap();
    assert!(body[start..].starts_with("xref\n"));
}

#[test]
fn vertical_dimension_text_uses_the_outside_of_the_part_when_it_fits() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("plate.svg");
    let shape = drilled_plate();
    let mut sheet = spec();
    for (at, expected_right) in [(129., true), (4., false), (173., false)] {
        sheet["dimensions"] = json!([{
            "view":"front","axis":"y","from":[120,7],"to":[120,15],"at":at,"tolerance":"+/-0.02"
        }]);
        export_drawing(&shape, &sheet, &path).unwrap();
        let svg = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<_> = svg.lines().collect();
        let label = lines
            .iter()
            .position(|line| line.contains(">8.00 +/-0.02</text>"))
            .unwrap();
        let text_x: f64 = lines[label]
            .split_once("x=\"")
            .unwrap()
            .1
            .split('"')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let dim_x: f64 = lines[label - 1]
            .split_once("points=\"")
            .unwrap()
            .1
            .split(',')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(
            text_x > dim_x,
            expected_right,
            "at {at}, line {dim_x}, text {text_x}"
        );
    }
}

#[test]
fn isometric_inset_draws_a_scaled_projection_with_four_selectable_corners() {
    let shape = drilled_plate();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("part.svg");
    let mut sheet = json!({"id":"pictorial","ref":"plate","paper":"A3","overall_dimensions":false});
    let mut outputs = Vec::new();
    for corner in ["front-right", "front-left", "rear-right", "rear-left"] {
        sheet["isometric"] = json!({"corner":corner,"height_mm":52,"scale":0.4});
        export_drawing(&shape, &sheet, &path).unwrap();
        let svg = std::fs::read_to_string(&path).unwrap();
        assert!(svg.contains("ISOMETRIC    1:2.5"));
        let points: Vec<_> = svg
            .lines()
            .filter(|line| line.contains("stroke-width=\"0.35\""))
            .filter_map(|line| line.strip_prefix("<polyline points=\""))
            .flat_map(|s| s.split('"').next().unwrap().split_whitespace())
            .map(|s| {
                let (x, y) = s.split_once(',').unwrap();
                [x.parse::<f64>().unwrap(), y.parse::<f64>().unwrap()]
            })
            .filter(|p| p[0] > 232. && p[1] < 61.)
            .collect();
        // A 100 x 60 x 8 box at a true isometric orientation.
        let expected = [
            160. / 2_f64.sqrt(),
            160. / 6_f64.sqrt() + 8. * (2_f64 / 3.).sqrt(),
        ];
        for (axis, length) in expected.into_iter().enumerate() {
            let lo = points.iter().map(|p| p[axis]).fold(f64::INFINITY, f64::min);
            let hi = points
                .iter()
                .map(|p| p[axis])
                .fold(f64::NEG_INFINITY, f64::max);
            assert!(
                (hi - lo - length * 0.4).abs() < 1e-3,
                "{corner}, axis {axis}, measured {}",
                hi - lo
            );
        }
        outputs.push(svg);
    }
    outputs.sort();
    outputs.dedup();
    assert_eq!(
        outputs.len(),
        4,
        "the asymmetric bore must move with the chosen corner"
    );
    for (options, field) in [
        (json!({"height_mm":999}), "height_mm"),
        (json!({"scale":80}), "scale"),
        (json!({"corner":"up"}), "corner"),
        (json!({"height":10}), "unknown field"),
    ] {
        sheet["isometric"] = options;
        let error = cadex::drawings::render(&shape, &sheet).err().unwrap();
        assert!(error.contains(field), "{error}");
    }
}

#[test]
fn invalid_dimension_reports_editable_model_coordinates() {
    let shape = drilled_plate();
    let mut sheet = spec();
    sheet["dimensions"][0]["from"] = json!([19.5, 7.0]);
    let error = cadex::drawings::render(&shape, &sheet).err().unwrap();
    assert!(
        error.contains("dimensions[0].from") && error.contains("nearest [20, 7]"),
        "{error}"
    );
    assert!(error.contains("snap tolerance 0.025 mm"), "{error}");
    sheet["dimensions"][0]["from"] = json!([20., 7.]);
    for (axis, to) in [("x", [120., 7.]), ("y", [20., 15.])] {
        sheet["dimensions"][0]["axis"] = json!(axis);
        sheet["dimensions"][0]["to"] = json!(to);
        sheet["dimensions"][0]["at"] = json!(9999.);
        let error = cadex::drawings::render(&shape, &sheet).err().unwrap();
        assert!(
            error.contains("dimensions[0].at") && error.contains("9999 mm"),
            "{error}"
        );
        let (_, range) = error.split_once("Allowed range ").expect("repair range");
        let (lo, rest) = range.split_once(" to ").unwrap();
        let (hi, _) = rest.split_once(" mm").unwrap();
        let (lo, hi) = (lo.parse::<f64>().unwrap(), hi.parse::<f64>().unwrap());
        assert!(lo < hi);
        for at in [lo + 0.01, hi - 0.01] {
            sheet["dimensions"][0]["at"] = json!(at);
            assert!(
                cadex::drawings::render(&shape, &sheet).is_ok(),
                "{axis} at {at}"
            );
        }
    }
}

#[test]
fn validation_preserves_existing_sheet() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("plate.svg");
    std::fs::write(&path, "previous approved sheet").unwrap();
    let shape = drilled_plate();
    for (field, value) in [
        ("scale", json!(100)),
        ("precision", json!(20)),
        ("notes", json!("missing list")),
        (
            "callouts",
            json!([{"view":"top","anchor":[65,40],"offset_mm":[5,7],"text":"HOLE"}]),
        ),
        (
            "dimensions",
            json!([{"view":"front","from":[20,7],"to":[120,7],"at":-10000}]),
        ),
    ] {
        let mut d = spec();
        d[field] = value;
        assert!(export_drawing(&shape, &d, &path).is_err(), "{field}");
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "previous approved sheet"
        );
    }
}

#[test]
fn step_reimport_measures_stepped_blind_bore_and_excludes_boss() {
    let plate = Solid::cube(DVec3::ZERO, DVec3::new(60., 40., 12.));
    let shaft = Solid::cylinder(4., 9. * DVec3::Z).translate(DVec3::new(46., 20., 11.));
    let blank = (&plate + &shaft).build_vec().unwrap().pop().unwrap();
    let pilot = Solid::cylinder(2., 11. * DVec3::Z).translate(DVec3::new(15., 10., 3.));
    let recess = Solid::cylinder(3.5, 4. * DVec3::Z).translate(DVec3::new(15., 10., 10.));
    let work = (&blank - &pilot).build_vec().unwrap().pop().unwrap();
    let finished = (&work - &recess).build_vec().unwrap();
    let mut step = Vec::new();
    Solid::write_step(&finished, &mut step).unwrap();
    let shape = Shape(Solid::read_step(&mut step.as_slice()).unwrap());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("section.svg");
    export_drawing(
        &shape,
        &json!({"id":"B","bore_table":true,"scale":1,"section_y":10}),
        &path,
    )
    .unwrap();
    let svg = std::fs::read_to_string(path).unwrap();
    let table = svg
        .split_once("AXIS-ALIGNED BORE SEGMENTS</text>")
        .unwrap()
        .1
        .split_once("stroke-width=\"0.45\"")
        .unwrap()
        .0;
    let cells = table
        .lines()
        .filter(|s| s.starts_with("<text"))
        .map(|s| s.split_once('>').unwrap().1.trim_end_matches("</text>"))
        .collect::<Vec<_>>();
    let start = cells.iter().position(|&s| s == "Length").unwrap() + 1;
    // Both steps start inside the material, including the blind floor at Z=3.
    // The turned boss diameter is absent.
    assert_eq!(
        &cells[start..],
        &[
            "Z", "15.00", "10.00", "3.00", "4.00", "7.00", "Z", "15.00", "10.00", "10.00", "7.00",
            "2.00"
        ]
    );
    assert!(svg.contains("SECTION A-A"));
    assert!(svg.contains("stroke-width=\"0.15\""));
}

#[test]
fn analytic_callout_updates_when_diameter_and_stock_change() {
    let dir = tempfile::tempdir().unwrap();
    let drawing = json!({"id":"PLATE","scale":1,"callouts":[{"view":"top",
        "bore_center":[20.,20.],"offset_mm":[8.,-12.],"tolerance":"+0.02/-0.00"}]});
    for (diameter, thickness) in [(6.6, 8.), (9., 12.)] {
        let plate = Solid::cube(DVec3::ZERO, DVec3::new(100., 60., thickness));
        let drill = Solid::cylinder(diameter / 2., DVec3::Z * (thickness + 2.))
            .translate(DVec3::new(20., 20., -1.));
        let shape = Shape((&plate - &drill).build_vec().unwrap());
        let path = dir.path().join("part.svg");
        export_drawing(&shape, &drawing, &path).unwrap();
        let svg = std::fs::read_to_string(path).unwrap();
        assert!(svg.contains(&format!("Ø{diameter:.2} THRU +0.02/-0.00")));
        assert!(!svg.contains("AXIS-ALIGNED BORE SEGMENTS"));
    }
}

#[test]
fn cuts_on_each_principal_plane_have_material_hatch_and_preserve_overall_dimensions() {
    let shape = drilled_plate();
    let dir = tempfile::tempdir().unwrap();
    for (axis, at) in [("x", 30.), ("y", 20.), ("z", 11.)] {
        let spec = json!({"id":"orthographic","section":{"axis":axis,"at":at}});
        let path = dir.path().join(format!("{axis}.svg"));
        export_drawing(&shape, &spec, &path).unwrap();
        let s = std::fs::read_to_string(path).unwrap();
        for text in ["SECTION A-A", "100.00", "60.00", "8.00"] {
            assert!(s.contains(&format!(">{text}</text>")), "{axis}: {text}");
        }
        assert!(s.contains("stroke-width=\"0.15\""), "{axis}");
    }
    let path = dir.path().join("outside.svg");
    assert!(
        export_drawing(
            &shape,
            &json!({"id":"err","section":{"axis":"x","at":19.0}}),
            &path
        )
        .is_err()
    );
}

#[test]
fn parts_list_and_balloons_require_matching_numbers_and_space() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("installation.svg");
    let shape = drilled_plate();
    let mut spec = json!({
        "id":"fixture","scale":1,"parts_list":[{"item":1,"quantity":2,"number":"QA-010","description":"Locating plate"}],
        "balloons":[{"view":"front","anchor":[70.,12.],"offset_mm":[12.,-18.],"item":1}]
    });
    export_drawing(&shape, &spec, &path).unwrap();
    let svg = std::fs::read_to_string(&path).unwrap();
    for text in ["PARTS LIST", "QA-010", "Locating plate"] {
        assert!(svg.contains(text));
    }
    spec["balloons"][0]["item"] = json!(2);
    assert!(export_drawing(&shape, &spec, &path).is_err());
    spec["balloons"] = json!([]);
    spec["parts_list"] = Value::Array(
        (1..80)
            .map(|i| json!({"item":i,"quantity":1,"number":"TEST","description":"large list"}))
            .collect(),
    );
    assert!(export_drawing(&shape, &spec, &path).is_err());
}

#[test]
fn angular_radial_geometric_and_thread_annotations_validate() {
    let shape = drilled_plate();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("annotated.svg");
    let mut spec = json!({"id":"detail","scale":1,
        "angular_dimensions":[{"view":"top","vertex":[20,10],"a":[20,70],"b":[120,10],"radius_mm":14,"tolerance":"±0.2°"}],
        "radial_dimensions":[{"view":"top","kind":"radius","center":[30,20],"anchor":[33.3,20],"offset_mm":[8,-7]}],
        "datum_flags":[{"view":"front","anchor":[70,7],"offset_mm":[0,11],"label":"A"}],
        "feature_controls":[{"view":"front","anchor":[70,15],"offset_mm":[-15,-7],"characteristic":"parallelism","zone_mm":0.015,"datums":["A"]}],
        "callouts":[{"view":"top","bore_center":[30,20],"offset_mm":[21,-11],"thread":"M8 x 1.25 - 6H","thread_depth":6.}]
    });
    export_drawing(&shape, &spec, &path).unwrap();
    let svg = std::fs::read_to_string(&path).unwrap();
    for text in [
        "90.00° ±0.2°",
        "R3.30",
        "0.015",
        "M8 x 1.25 - 6H x 6.00 DEEP",
    ] {
        assert!(svg.contains(text), "{text}");
    }
    spec["callouts"][0]["thread_depth"] = json!(9);
    assert!(
        export_drawing(&shape, &spec, &path)
            .unwrap_err()
            .contains("Thread depth")
    );
    spec["callouts"] = json!([]);
    spec["feature_controls"][0]["datums"] = json!(["B"]);
    assert!(
        export_drawing(&shape, &spec, &path)
            .unwrap_err()
            .contains("undefined sheet datum")
    );
}

#[test]
fn prepared_outputs_and_enlarged_detail_preserve_local_scale() {
    use cadex::drawings::render;
    let dir = tempfile::tempdir().unwrap();
    let part = drilled_plate();
    let mut drawing = json!({
        "id":"hole_detail","sheet_number":2,"sheet_count":3,"scale":1,
        "detail":{"source":"top","center":[30,20],"size":[12,12],"scale":4},
        "radial_dimensions":[{"view":"detail","kind":"diameter","center":[30,20],"anchor":[33.3,20],"offset_mm":[8,-9],"fit":"H7"}]
    });
    let prepared = render(&part, &drawing).unwrap();
    prepared.validate_formats().unwrap();
    for ext in ["pdf", "svg"] {
        let path = dir.path().join(format!("detail.{ext}"));
        prepared.write(&path).unwrap();
        let data = std::fs::read_to_string(path).unwrap();
        assert!(data.contains("Sheet 2/3") && data.contains("DETAIL B    4:1"));
        assert!(data.contains("6.60 H7"));
        if ext == "svg" {
            // A 6.6 mm hole at 4:1 occupies 26.4 mm on the physical sheet.
            let path_pts = data
                .lines()
                .filter(|line| line.contains("stroke-width=\"0.35\""))
                .filter_map(|line| line.strip_prefix("<polyline points=\""))
                .filter_map(|line| line.split_once('"').map(|(coords, _)| coords))
                .flat_map(str::split_whitespace)
                .filter_map(|p| p.split_once(','))
                .map(|(x, y)| [x.parse::<f64>().unwrap(), y.parse::<f64>().unwrap()])
                .filter(|p| p[0] > 300. && p[0] < 340. && p[1] < 60.)
                .collect::<Vec<_>>();
            for axis in [0, 1] {
                let lo = path_pts
                    .iter()
                    .map(|p| p[axis])
                    .fold(f64::INFINITY, f64::min);
                let hi = path_pts
                    .iter()
                    .map(|p| p[axis])
                    .fold(f64::NEG_INFINITY, f64::max);
                assert!((hi - lo - 26.4).abs() < 0.03, "axis {axis}: {}", hi - lo);
            }
        }
    }
    drawing["title"] = json!("非");
    let prepared = render(&part, &drawing).unwrap();
    assert!(prepared.validate_formats().is_err());
    assert!(prepared.write(&dir.path().join("fallback.svg")).is_ok());
    assert!(prepared.write(&dir.path().join("invalid.pdf")).is_err());
    drawing["sheet_number"] = json!(4);
    assert!(render(&part, &drawing).is_err());
}
