#include "step_repair.hxx"
#include <BRepAdaptor_Curve.hxx>
#include <GeomConvert_BSplineCurveToBezierCurve.hxx>
#include <Geom_BezierCurve.hxx>
#include <Geom_BSplineCurve.hxx>
#include <TopExp.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Edge.hxx>
#include <algorithm>
#include <cmath>
#include <limits>
#include <stdexcept>
#include <string>

namespace {
// Bound the short extrapolated interval that a decimal STEP range can add
// just outside the natural knots. In Bernstein form the summed magnitudes of
// all nonendpoint coefficients are (1+2h)^n - (1+h)^n, at most (1+2h)^n-1.
double end_extension(const Geom_BezierCurve &curve, double h) {
    if (h <= 0.)
        return 0.;
    const double extra = std::expm1(curve.Degree() * std::log1p(2 * h));
    double min_w = 1e100, max_w = 0., diameter = 0.;
    for (int i = 1; i <= curve.NbPoles(); ++i) {
        min_w = std::min(min_w, curve.Weight(i));
        max_w = std::max(max_w, curve.Weight(i));
        diameter = std::max(diameter, 2. * curve.Pole(i).Distance(curve.Pole(1)));
    }
    if (!(min_w > max_w * extra))
        throw std::runtime_error("Unbounded spline extrapolation");
    return diameter * max_w * extra / (min_w - max_w * extra);
}

struct Arcs {
    GeomConvert_BSplineCurveToBezierCurve pieces;
    double overhang;
    Arcs(const BRepAdaptor_Curve &curve, const occ::handle<Geom_BSplineCurve> &basis)
        : pieces(basis, std::max(curve.FirstParameter(), basis->FirstParameter()),
                 std::min(curve.LastParameter(), basis->LastParameter()), 0.),
          overhang(0.) {
        if (pieces.NbArcs() == 0 ||
            (basis->IsPeriodic() && (curve.FirstParameter() < basis->FirstParameter() ||
                                     curve.LastParameter() > basis->LastParameter())))
            throw std::runtime_error("Empty spline or periodic interval crossing its seam");
        const int n = pieces.NbArcs();
        NCollection_Array1<double> knots(1, n + 1);
        pieces.Knots(knots);
        overhang = end_extension(*pieces.Arc(1),
                                 (knots(1) - curve.FirstParameter()) / (knots(2) - knots(1))) +
                   end_extension(*pieces.Arc(n),
                                 (curve.LastParameter() - knots(n + 1)) / (knots(n + 1) - knots(n)));
    }
};

double bezier_bound(const Geom_BezierCurve &a, const Geom_BezierCurve &b) {
    if (a.NbPoles() != b.NbPoles())
        throw std::runtime_error("Different rational Bezier degrees");
    double movement = 0., size = 0., small = std::numeric_limits<double>::infinity(), large = 0.;
    for (int i = 1; i <= a.NbPoles(); ++i) {
        movement = std::max(movement, a.Pole(i).Distance(b.Pole(i)));
        size = std::max(size, 2. * b.Pole(i).Distance(b.Pole(1)));
        const double ratio = b.Weight(i) / a.Weight(i);
        if (!(ratio > 0. && std::isfinite(ratio)))
            throw std::runtime_error("Invalid spline weight");
        small = std::min(small, ratio);
        large = std::max(large, ratio);
    }
    // Positive rational Bernstein coefficients form a convex combination.
    // After moving poles, rescaling the weights changes the normalized
    // coefficients by at most large/small - 1 times each original weight.
    return movement + size * (large / small - 1.);
}

double curve_bound(const BRepAdaptor_Curve &a, const BRepAdaptor_Curve &b) {
    if (a.GetType() != b.GetType())
        throw std::runtime_error("Different 3D curve types");
    if (a.GetType() == GeomAbs_Line) {
        return std::max(a.Value(a.FirstParameter()).Distance(b.Value(b.FirstParameter())),
                        a.Value(a.LastParameter()).Distance(b.Value(b.LastParameter())));
    }
    if (a.GetType() == GeomAbs_Circle) {
        const auto ca = a.Circle(), cb = b.Circle();
        gp_Pnt p, q;
        gp_Vec u, v;
        a.D1(a.FirstParameter(), p, u);
        b.D1(b.FirstParameter(), q, v);
        const gp_Vec x(ca.Location(), p), y(cb.Location(), q);
        const double span =
            (a.LastParameter() - a.FirstParameter()) - (b.LastParameter() - b.FirstParameter());
        return ca.Location().Distance(cb.Location()) + (x - y).Magnitude() + (u - v).Magnitude() +
               cb.Radius() * std::abs(span);
    }
    if (a.GetType() != GeomAbs_BSplineCurve)
        throw std::runtime_error("Unsupported 3D curve type");
    Arcs left(a, a.BSpline()), right(b, b.BSpline());
    if (left.pieces.NbArcs() != right.pieces.NbArcs())
        throw std::runtime_error("Spline span count changed");
    double bound = 0.;
    for (int j = 1; j <= left.pieces.NbArcs(); ++j)
        bound = std::max(bound, bezier_bound(*left.pieces.Arc(j), *right.pieces.Arc(j)));
    return bound + left.overhang + right.overhang;
}
} // namespace

double cadex_exchange_curve_bound(const TopoDS_Shape &corrected, const TopoDS_Shape &reopened) {
    NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> before, after;
    TopExp::MapShapes(corrected, TopAbs_EDGE, before);
    TopExp::MapShapes(reopened, TopAbs_EDGE, after);
    if (before.Extent() != after.Extent())
        throw std::runtime_error("STEP translation changed edge count");
    double maximum = 0.;
    for (int i = 1; i <= before.Extent(); ++i) {
        const BRepAdaptor_Curve a(TopoDS::Edge(before(i))), b(TopoDS::Edge(after(i)));
        const double scale = 1. + a.Value(a.FirstParameter()).XYZ().Modulus() +
                             b.Value(b.LastParameter()).XYZ().Modulus();
        const double bound =
            curve_bound(a, b) + 4096. * std::numeric_limits<double>::epsilon() * scale;
        if (!(bound <= 1e-7))
            throw std::runtime_error("STEP translation changed 3D trim at edge " + std::to_string(i) +
                                     " beyond 1e-7 mm");
        maximum = std::max(maximum, bound);
    }
    return maximum;
}
