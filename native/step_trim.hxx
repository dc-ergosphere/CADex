#pragma once

class TopoDS_Shape;

// Re-express spline-edge trims on cylinders without changing 3D geometry.
// The caller owns an independent, deserialized copy of the shape.
bool cadex_refine_cylindrical_trims(const TopoDS_Shape& shape);
