#pragma once

class TopoDS_Shape;
class TopoDS_Face;
class TopoDS_Edge;
class gp_Cylinder;

double cadex_trim_discrepancy(const TopoDS_Edge&, const TopoDS_Face&);
bool cadex_refine_cylindrical_trim(const TopoDS_Face&, const TopoDS_Edge&, const gp_Cylinder&);

// Re-express spline and ellipse trims on analytic supports without changing 3D geometry.
// The caller owns an independent, deserialized copy of the shape.
bool cadex_refine_export_trims(const TopoDS_Shape& shape);
void cadex_rebuild_same_parameter(const TopoDS_Shape& shape);
