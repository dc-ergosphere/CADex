use super::{Mark, Sheet};
use dxf::{
    Drawing, LwPolylineVertex, Point as P,
    entities::{Entity, EntityType, LwPolyline, Solid, Text},
    enums::{AcadVersion, DrawingUnits, Units},
    tables::{Layer, LineType},
};

/// A drawing sheet in paper millimetres, including annotation geometry.
pub(super) fn encode(sheet: &Sheet) -> Result<Vec<u8>, String> {
    let mut doc = Drawing::new();
    doc.header.version = AcadVersion::R2007;
    doc.header.default_drawing_units = Units::Millimeters;
    doc.header.drawing_units = DrawingUnits::Metric;
    doc.add_line_type(LineType {
        name: "CADexHidden".into(),
        description: "Hidden 2 mm, gap 1 mm".into(),
        total_pattern_length: 3.,
        element_count: 2,
        dash_dot_space_lengths: vec![2., -1.],
        ..Default::default()
    });
    for name in ["LINEWORK", "HIDDEN", "ANNOTATION"] {
        doc.add_layer(Layer {
            name: name.into(),
            ..Default::default()
        });
    }
    let pt = |p: &[f64; 2]| P::new(p[0], sheet.size[1] - p[1], 0.);
    for mark in &sheet.marks {
        let (entity, layer, weight) = match mark {
            Mark::Line(p, w, hidden) => {
                let mut curve = LwPolyline {
                    vertices: p
                        .iter()
                        .map(|xy| LwPolylineVertex {
                            x: xy[0],
                            y: sheet.size[1] - xy[1],
                            ..Default::default()
                        })
                        .collect(),
                    ..Default::default()
                };
                if p.len() > 2 && p.first() == p.last() {
                    curve.vertices.pop();
                    curve.set_is_closed(true);
                }
                (
                    EntityType::LwPolyline(curve),
                    if *hidden { "HIDDEN" } else { "LINEWORK" },
                    (*w * 100.).round() as i16,
                )
            }
            Mark::Triangle(p) => (
                EntityType::Solid(Solid {
                    first_corner: pt(&p[0]),
                    second_corner: pt(&p[1]),
                    third_corner: pt(&p[2]),
                    fourth_corner: pt(&p[2]),
                    ..Default::default()
                }),
                "ANNOTATION",
                0,
            ),
            Mark::Text(p, height, text) => (
                EntityType::Text(Text {
                    location: pt(p),
                    text_height: *height,
                    value: text.clone(),
                    ..Default::default()
                }),
                "ANNOTATION",
                0,
            ),
        };
        let mut entity = Entity::new(entity);
        entity.common.layer = layer.into();
        entity.common.lineweight_enum_value = weight;
        if layer == "HIDDEN" {
            entity.common.line_type_name = "CADexHidden".into();
        }
        doc.add_entity(entity);
    }
    let mut bytes = Vec::new();
    doc.save(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes)
}
