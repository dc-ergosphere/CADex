#include "step_trim.hxx"
#include <TopoDS_Edge.hxx>
#include <TopoDS_Face.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepLib_CheckCurveOnSurface.hxx>
#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <ElSLib.hxx>
#include <Geom2d_BSplineCurve.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Precision.hxx>
#include <Standard_Failure.hxx>
#include <TopExp_Explorer.hxx>
#include <TopoDS.hxx>
#include <algorithm>
#include <cmath>
#include <limits>
#include <vector>

namespace {
// Project on the actual cylinder, then lift its periodic angular coordinate
// onto the same branch as the face's original trim (including at its seam).
struct ProjectedPoint {
    gp_XY point;
    gp_XY derivative;
};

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
    constexpr double turn = 6.28318530717958647693;
    u += turn * std::round((original.Value(t).X() - u) / turn);
    return {{u, v}, {tangent.Dot(du) / (radial * cylinder.Radius()), tangent.Dot(dv)}};
}

// Use the projected curve and its derivative at each sample. Cubic Hermite
// spans share these derivatives. Double interior knots encode that continuity
// directly in the STEP representation and survive downstream Boolean checks.
occ::handle<Geom2d_BSplineCurve> projected_trim(const gp_Cylinder &cylinder,
                                                const Geom_BSplineCurve &curve,
                                                const Geom2d_Curve &original,
                                                const std::vector<double> &spans, int divisions) {
    const int segments = static_cast<int>(spans.size() - 1) * divisions;
    NCollection_Array1<gp_Pnt2d> poles(1, 2 * segments + 2);
    NCollection_Array1<double> knots(1, segments + 1);
    NCollection_Array1<int> multiplicity(1, segments + 1);
    multiplicity.Init(2);
    multiplicity.ChangeFirst() = multiplicity.ChangeLast() = 4;
    knots.ChangeFirst() = spans.front();
    auto start = project(spans.front(), cylinder, curve, original);
    poles.ChangeFirst() = gp_Pnt2d(start.point);
    int segment = 0;
    for (std::size_t k = 1; k < spans.size(); ++k) {
        const double lo = spans[k - 1], hi = spans[k];
        for (int j = 0; j < divisions; ++j) {
            const double a = knots(segment + 1);
            const double b = j + 1 == divisions ? hi : lo + (hi - lo) * (j + 1) / divisions;
            const auto end = project(b, cylinder, curve, original);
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

bool cadex_refine_cylindrical_trim(const TopoDS_Face &face, const TopoDS_Edge &edge,
                                   const gp_Cylinder &cylinder) {
    if (BRep_Tool::Degenerated(edge) || BRep_Tool::IsClosed(edge, face) ||
        !BRep_Tool::SameParameter(edge) || !BRep_Tool::SameRange(edge))
        return false;
    double first, last, uv_first, uv_last;
    const auto curve = occ::handle<Geom_BSplineCurve>::DownCast(BRep_Tool::Curve(edge, first, last));
    if (curve.IsNull() || !(first < last))
        return false;
    const auto original = BRep_Tool::CurveOnSurface(edge, face, uv_first, uv_last);
    if (original.IsNull() || first != uv_first || last != uv_last)
        return false;
    const double initial = cadex_trim_discrepancy(edge, face);
    if (!std::isfinite(initial) || initial < Precision::Confusion() * 0.75)
        return false;
    const double tolerance = BRep_Tool::Tolerance(edge);
    const double target = 0.9 * std::min({initial, tolerance, Precision::Confusion()});
    std::vector<double> spans{first};
    for (int i = 2; i < curve->NbKnots(); ++i) {
        const double knot = curve->Knot(i);
        if (knot > first && knot < last)
            spans.push_back(knot);
    }
    spans.push_back(last);
    const BRep_Builder builder;
    // A large or poorly approximated imported trim can be unrepresentable to
    // this bound. Keep its original curve and let the original check stand.
    for (int divisions = 1; divisions <= 64 && (spans.size() - 1) * divisions <= 4096;
         divisions *= 2) {
        const auto candidate = projected_trim(cylinder, *curve, *original, spans, divisions);
        builder.UpdateEdge(edge, candidate, face, tolerance);
        if (cadex_trim_discrepancy(edge, face) <= target)
            return true;
        builder.UpdateEdge(edge, original, face, tolerance);
    }
    return false;
}

bool cadex_refine_cylindrical_trims(const TopoDS_Shape &shape) {
    bool changed = false;
    for (TopExp_Explorer fs(shape, TopAbs_FACE); fs.More(); fs.Next()) {
        const auto face = TopoDS::Face(fs.Current());
        const BRepAdaptor_Surface surface(face);
        if (surface.GetType() != GeomAbs_Cylinder)
            continue;
        const auto cylinder = surface.Cylinder();
        for (TopExp_Explorer es(face, TopAbs_EDGE); es.More(); es.Next()) {
            if (cadex_refine_cylindrical_trim(face, TopoDS::Edge(es.Current()), cylinder))
                changed = true;
        }
    }
    return changed;
}
