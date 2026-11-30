#include "step_trim.hxx"
#include <TopoDS_Edge.hxx>
#include <TopoDS_Face.hxx>
#include <BRepAdaptor_Curve.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepLib.hxx>
#include <BRepLib_CheckCurveOnSurface.hxx>
#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <ElSLib.hxx>
#include <Geom2d_BSplineCurve.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Precision.hxx>
#include <Standard_Failure.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopoDS.hxx>
#include <algorithm>
#include <cmath>
#include <limits>
#include <stdexcept>
#include <type_traits>
#include <vector>

namespace {
// Project on the actual cylinder, then lift its periodic angular coordinate
// onto the same branch as the face's original trim (including at its seam).
struct ProjectedPoint {
    gp_XY point;
    gp_XY derivative;
};

double unwrap(double value, double reference) {
    constexpr double turn = 6.28318530717958647693;
    return value + turn * std::round((reference - value) / turn);
}

ProjectedPoint project(double t, const gp_Cylinder &cylinder, const Geom_Curve &curve,
                       const Geom2d_Curve &original) {
    gp_Pnt p, base;
    gp_Vec tangent, du, dv;
    curve.D1(t, p, tangent);
    double u, v;
    ElSLib::Parameters(cylinder, p, u, v);
    ElSLib::D1(u, v, cylinder, base, du, dv);
    const gp_Vec delta(cylinder.Location(), p);
    const double radial = (delta - dv * delta.Dot(dv)).Magnitude();
    if (radial <= Precision::Confusion())
        throw Standard_Failure("Indeterminate cylindrical azimuth");
    u = unwrap(u, original.Value(t).X());
    return {{u, v}, {tangent.Dot(du) / (radial * cylinder.Radius()), tangent.Dot(dv)}};
}

// Cone and torus parameters are orthogonal. Project the edge tangent onto the
// two parameter directions for the Hermite fit and check the resulting 3D error.
template <typename Surface>
ProjectedPoint project(double t, const Surface &surface, const Geom_Curve &curve,
                       const Geom2d_Curve &original) {
    gp_Pnt point, base;
    gp_Vec tangent, du, dv;
    curve.D1(t, point, tangent);
    double u, v;
    ElSLib::Parameters(surface, point, u, v);
    ElSLib::D1(u, v, surface, base, du, dv);
    if (du.SquareMagnitude() <= Precision::SquareConfusion() ||
        dv.SquareMagnitude() <= Precision::SquareConfusion())
        throw Standard_Failure("Indeterminate trim parameter at a surface singularity");
    const auto previous = original.Value(t);
    u = unwrap(u, previous.X());
    if constexpr (std::is_same_v<Surface, gp_Torus>)
        v = unwrap(v, previous.Y());
    return {{u, v}, {tangent.Dot(du) / du.SquareMagnitude(), tangent.Dot(dv) / dv.SquareMagnitude()}};
}

// Use the projected curve and its derivative at each sample. Cubic Hermite
// spans share these derivatives. Double interior knots encode that continuity
// directly in the STEP representation and survive downstream Boolean checks.
template <typename Surface>
occ::handle<Geom2d_BSplineCurve> projected_trim(const Surface &surface,
                                                const Geom_Curve &curve,
                                                const Geom2d_Curve &original,
                                                const std::vector<double> &spans, int divisions) {
    const int segments = static_cast<int>(spans.size() - 1) * divisions;
    NCollection_Array1<gp_Pnt2d> poles(1, 2 * segments + 2);
    NCollection_Array1<double> knots(1, segments + 1);
    NCollection_Array1<int> multiplicity(1, segments + 1);
    multiplicity.Init(2);
    multiplicity.ChangeFirst() = multiplicity.ChangeLast() = 4;
    knots.ChangeFirst() = spans.front();
    auto start = project(spans.front(), surface, curve, original);
    poles.ChangeFirst() = gp_Pnt2d(start.point);
    int segment = 0;
    for (std::size_t k = 1; k < spans.size(); ++k) {
        const double lo = spans[k - 1], hi = spans[k];
        for (int j = 0; j < divisions; ++j) {
            const double a = knots(segment + 1);
            const double b = j + 1 == divisions ? hi : lo + (hi - lo) * (j + 1) / divisions;
            const auto end = project(b, surface, curve, original);
            const double h = (b - a) / 3.;
            poles(2 * segment + 2) = gp_Pnt2d(start.point + start.derivative * h);
            poles(2 * segment + 3) = gp_Pnt2d(end.point - end.derivative * h);
            knots(++segment + 1) = b;
            start = end;
        }
    }
    poles.ChangeLast() = gp_Pnt2d(start.point);
    return new Geom2d_BSplineCurve(poles, knots, multiplicity, 3);
}

} // namespace

double cadex_trim_discrepancy(const TopoDS_Edge &edge, const TopoDS_Face &face) {
    BRepLib_CheckCurveOnSurface check(edge, face);
    check.Perform();
    return check.IsDone() ? check.MaxDistance() : std::numeric_limits<double>::infinity();
}

template <typename Surface>
static bool refine_trim(const TopoDS_Face &face, const TopoDS_Edge &edge,
                        const Surface &surface, bool include_ellipses) {
    if (BRep_Tool::Degenerated(edge) || BRep_Tool::IsClosed(edge, face) ||
        !BRep_Tool::SameParameter(edge) || !BRep_Tool::SameRange(edge))
        return false;
    double first, last, uv_first, uv_last;
    const auto curve = BRep_Tool::Curve(edge, first, last);
    if (curve.IsNull() || !(first < last))
        return false;
    const auto spline = occ::handle<Geom_BSplineCurve>::DownCast(curve);
    const bool ellipse = include_ellipses && BRepAdaptor_Curve(edge).GetType() == GeomAbs_Ellipse;
    if (spline.IsNull() && !ellipse)
        return false;
    const auto original = BRep_Tool::CurveOnSurface(edge, face, uv_first, uv_last);
    if (original.IsNull() || first != uv_first || last != uv_last)
        return false;
    const double initial = cadex_trim_discrepancy(edge, face);
    const bool reader_sensitive = ellipse || !std::is_same_v<Surface, gp_Cylinder>;
    if (!std::isfinite(initial) || (!reader_sensitive && initial < Precision::Confusion() * 0.75))
        return false;
    const double tolerance = BRep_Tool::Tolerance(edge);
    // A valid conic trim in the source can be approximated differently by STEP.
    // Bind its replacement to the original edge tolerance and kernel precision.
    const double target = 0.9 * std::min({tolerance, Precision::Confusion(),
                                         reader_sensitive ? Precision::Confusion() : initial});
    std::vector<double> spans{first};
    for (int i = 2; !spline.IsNull() && i < spline->NbKnots(); ++i) {
        const double knot = spline->Knot(i);
        if (knot > first && knot < last)
            spans.push_back(knot);
    }
    spans.push_back(last);
    const BRep_Builder builder;
    // A large or poorly approximated imported trim can be unrepresentable to
    // this bound. Keep its original curve and let the original check stand.
    // An elliptic notch can span the entire long side of an oblique cut without
    // an interior knot. A spline already starts with each of its own knot spans.
    const int max_divisions = ellipse ? 1024 : 64;
    for (int divisions = 1; divisions <= max_divisions && (spans.size() - 1) * divisions <= 4096;
         divisions *= 2) {
        const auto candidate = projected_trim(surface, *curve, *original, spans, divisions);
        builder.UpdateEdge(edge, candidate, face, tolerance);
        if (cadex_trim_discrepancy(edge, face) <= target)
            return true;
        builder.UpdateEdge(edge, original, face, tolerance);
    }
    return false;
}

bool cadex_refine_cylindrical_trim(const TopoDS_Face &face, const TopoDS_Edge &edge,
                                   const gp_Cylinder &cylinder) {
    return refine_trim(face, edge, cylinder, false);
}

bool cadex_refine_export_trims(const TopoDS_Shape &shape) {
    bool changed = false;
    for (TopExp_Explorer fs(shape, TopAbs_FACE); fs.More(); fs.Next()) {
        const auto face = TopoDS::Face(fs.Current());
        const BRepAdaptor_Surface surface(face);
        const auto type = surface.GetType();
        if (type != GeomAbs_Cylinder && type != GeomAbs_Cone && type != GeomAbs_Torus)
            continue;
        for (TopExp_Explorer es(face, TopAbs_EDGE); es.More(); es.Next()) {
            const auto edge = TopoDS::Edge(es.Current());
            if (type == GeomAbs_Cylinder)
                changed |= refine_trim(face, edge, surface.Cylinder(), true);
            else if (type == GeomAbs_Cone)
                changed |= refine_trim(face, edge, surface.Cone(), true);
            else
                changed |= refine_trim(face, edge, surface.Torus(), true);
        }
    }
    return changed;
}

void cadex_rebuild_same_parameter(const TopoDS_Shape &shape) {
    NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> topology;
    for (const auto type : {TopAbs_VERTEX, TopAbs_EDGE, TopAbs_FACE})
        TopExp::MapShapes(shape, type, topology);
    const auto tolerance = [](const TopoDS_Shape &s) {
        switch (s.ShapeType()) {
        case TopAbs_VERTEX: return BRep_Tool::Tolerance(TopoDS::Vertex(s));
        case TopAbs_EDGE: return BRep_Tool::Tolerance(TopoDS::Edge(s));
        default: return BRep_Tool::Tolerance(TopoDS::Face(s));
        }
    };
    std::vector<double> before;
    for (int i = 1; i <= topology.Extent(); ++i)
        before.push_back(tolerance(topology(i)));
    // Force reconstruction of trims even when the source carries a SameParameter flag.
    BRepLib::SameParameter(shape, 1e-8, true);
    for (int i = 1; i <= topology.Extent(); ++i) {
        if (tolerance(topology(i)) > before[i - 1] + 1e-12)
            throw std::runtime_error("Rebuilding edge parameters increased a source topology tolerance");
    }
}
