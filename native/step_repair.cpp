#include "step_repair.hxx"
#include "step_trim.hxx"
#include <BRepAdaptor_Surface.hxx>
#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <ElSLib.hxx>
#include <Geom2d_BSplineCurve.hxx>
#include <Geom_BSplineCurve.hxx>
#include <GeomConvert_BSplineCurveToBezierCurve.hxx>
#include <Geom_BezierCurve.hxx>
#include <Precision.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Edge.hxx>
#include <TopoDS_Face.hxx>
#include <TopoDS_Vertex.hxx>
#include <algorithm>
#include <array>
#include <cmath>
#include <limits>
#include <stdexcept>
#include <string>
#include <vector>

namespace {
using Spline = occ::handle<Geom_BSplineCurve>;
using UV = occ::handle<Geom2d_Curve>;
struct Side {
    TopoDS_Face face;
    int index;
    gp_Cylinder cylinder;
    UV original;
    double initial;
};

[[noreturn]] void reject(int edge, const std::string &reason) {
    throw std::runtime_error("Cannot repair edge " + std::to_string(edge) + ": " + reason);
}

// Fix the original azimuth on cylinder a. Its generator is a straight line;
// intersect it with b and select the only root inside the authorized ball.
gp_Pnt crossing(const gp_Pnt &p, const gp_Cylinder &a, const gp_Cylinder &b, double cap, int edge) {
    double u, v;
    ElSLib::Parameters(a, p, u, v);
    const gp_Pnt base = ElSLib::Value(u, v, a);
    const gp_Vec direction(a.Axis().Direction()), normal(b.Axis().Direction());
    const gp_Vec delta(b.Location(), base);
    const auto d = direction - normal * direction.Dot(normal);
    const auto w = delta - normal * delta.Dot(normal);
    const double aa = d.SquareMagnitude(), bb = 2 * d.Dot(w);
    const double cc = w.SquareMagnitude() - b.Radius() * b.Radius();
    const double discr = bb * bb - 4 * aa * cc;
    if (!(aa > 1e-12 && discr > 0))
        reject(edge, "parallel, tangent or separated cylinders");
    const double q = -0.5 * (bb + std::copysign(std::sqrt(discr), bb));
    const auto first = base.Translated(direction * (q / aa));
    const auto other = base.Translated(direction * (cc / q));
    const bool near_first = p.Distance(first) <= cap, near_other = p.Distance(other) <= cap;
    if (near_first == near_other)
        reject(edge,
               near_first ? "ambiguous branches inside drift cap" : "intersection exceeds drift cap");
    return near_first ? first : other;
}

gp_XY parameter(const Side &side, const gp_Pnt &point, double t) {
    double u, v;
    ElSLib::Parameters(side.cylinder, point, u, v);
    constexpr double turn = 6.28318530717958647693;
    u += turn * std::round((side.original->Value(t).X() - u) / turn);
    return {u, v};
}

// Cubic Bezier controls from values at t=0, 1/3, 2/3, 1.
template <class T> std::array<T, 4> controls(const std::array<T, 4> &p) {
    return {p[0], (p[1] * 18. - p[2] * 9. - p[0] * 5. + p[3] * 2.) / 6.,
            (p[2] * 18. - p[1] * 9. - p[3] * 5. + p[0] * 2.) / 6., p[3]};
}

double repair_cubic(const TopoDS_Edge &edge, int index, std::array<Side, 2> &sides, double cap) {
    double lo, hi;
    const auto old = Spline::DownCast(BRep_Tool::Curve(edge, lo, hi));
    if (old.IsNull() || old->IsRational() || old->Degree() > 3 || old->IsPeriodic() ||
        !edge.Location().IsIdentity() || !(lo < hi))
        reject(index, "requires a nonperiodic polynomial cubic or lower-degree 3D spline");
    // The first/last knots delimit the polynomial domain, not interior breaks.
    // A STEP range can extend just past either one by floating-point roundoff.
    GeomConvert_BSplineCurveToBezierCurve original_spans(old);
    const int count = original_spans.NbArcs();
    if (count < 1 || count > 4096)
        reject(index, "unsupported spline subdivision count");
    NCollection_Array1<double> domain(1, count + 1);
    original_spans.Knots(domain);
    std::vector<double> cuts{lo};
    for (int i = 2; i <= count; ++i) {
        const double k = domain(i);
        if (k > lo && k < hi)
            cuts.push_back(k);
    }
    cuts.push_back(hi);
    if (sides[0].cylinder.Radius() > sides[1].cylinder.Radius())
        std::swap(sides[0], sides[1]);
    const auto point = [&](double t) {
        return crossing(old->Value(t), sides[0].cylinder, sides[1].cylinder, cap, index);
    };
    TopoDS_Vertex start, end;
    TopExp::Vertices(edge, start, end);
    if (start.IsNull() || end.IsNull() ||
        point(lo).Distance(BRep_Tool::Pnt(start)) > BRep_Tool::Tolerance(start) ||
        point(hi).Distance(BRep_Tool::Pnt(end)) > BRep_Tool::Tolerance(end))
        reject(index, "new endpoints fall outside existing vertex tolerances");

    const double tol = BRep_Tool::Tolerance(edge);
    const BRep_Builder builder;
    for (int n = 1; n <= 64 && (cuts.size() - 1) * n <= 4096; n *= 2) {
        const int segments = (static_cast<int>(cuts.size()) - 1) * n;
        NCollection_Array1<double> knots(1, segments + 1);
        NCollection_Array1<int> mult(1, segments + 1);
        NCollection_Array1<gp_Pnt> poles(1, segments * 3 + 1);
        NCollection_Array1<gp_Pnt2d> uv0(1, segments * 3 + 1), uv1(1, segments * 3 + 1);
        mult.Init(3);
        mult.ChangeFirst() = mult.ChangeLast() = 4;
        knots.ChangeFirst() = lo;
        int segment = 0;
        double bound = 0;
        for (std::size_t k = 1; k < cuts.size(); ++k) {
            int span = 1;
            while (span < count && cuts[k - 1] >= domain(span + 1))
                ++span;
            const double origin = domain(span), width = domain(span + 1) - origin;
            for (int j = 0; j < n; ++j) {
                const double a = knots(segment + 1);
                const double b =
                    j + 1 == n ? cuts[k] : cuts[k - 1] + (cuts[k] - cuts[k - 1]) * (j + 1) / n;
                // Recover the source controls by exact Bezier subdivision and
                // degree elevation, independent of the four fit samples.
                const auto before = original_spans.Arc(span);
                before->Segment((a - origin) / width, (b - origin) / width);
                if (before->Degree() < 3)
                    before->Increase(3);
                std::array<gp_XYZ, 4> after;
                std::array<gp_XY, 4> left, right;
                for (int h = 0; h < 4; ++h) {
                    const double t = h == 3 ? b : a + (b - a) * h / 3.;
                    const auto p = point(t);
                    after[h] = p.XYZ();
                    left[h] = parameter(sides[0], p, t);
                    right[h] = parameter(sides[1], p, t);
                }
                after = controls(after);
                left = controls(left);
                right = controls(right);
                for (int h = 0; h < 4; ++h) {
                    const int pole = segment * 3 + h + 1;
                    poles(pole) = gp_Pnt(after[h]);
                    uv0(pole) = gp_Pnt2d(left[h]);
                    uv1(pole) = gp_Pnt2d(right[h]);
                    // The same-parameter difference is cubic on every knot
                    // span and stays inside these difference controls' hull.
                    // Pad computed controls for floating-point evaluation.
                    const double scale =
                        1. + before->Pole(h + 1).XYZ().Modulus() + after[h].Modulus();
                    const double pad = 4096. * std::numeric_limits<double>::epsilon() * scale;
                    bound = std::max(bound, (after[h] - before->Pole(h + 1).XYZ()).Modulus() + pad);
                }
                knots(++segment + 1) = b;
            }
        }
        if (bound > cap)
            continue;
        const Spline candidate = new Geom_BSplineCurve(poles, knots, mult, 3);
        const UV first = new Geom2d_BSplineCurve(uv0, knots, mult, 3);
        const UV second = new Geom2d_BSplineCurve(uv1, knots, mult, 3);
        builder.UpdateEdge(edge, candidate, tol);
        builder.UpdateEdge(edge, first, sides[0].face, tol);
        builder.UpdateEdge(edge, second, sides[1].face, tol);
        const double error = std::max(cadex_trim_discrepancy(edge, sides[0].face),
                                      cadex_trim_discrepancy(edge, sides[1].face));
        if (error <= 0.9 * std::min(tol, Precision::Confusion()))
            return bound;
        builder.UpdateEdge(edge, old, tol);
        builder.UpdateEdge(edge, sides[0].original, sides[0].face, tol);
        builder.UpdateEdge(edge, sides[1].original, sides[1].face, tol);
    }
    reject(index, "no cubic solution within the drift cap and original tolerances");
}
} // namespace

void cadex_analyse_trims(const TopoDS_Shape &shape, bool repair, double cap, void *ctx,
                         TrimObserver report) {
    NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> faces;
    NCollection_IndexedDataMap<TopoDS_Shape, NCollection_List<TopoDS_Shape>, TopTools_ShapeMapHasher>
        edges;
    TopExp::MapShapes(shape, TopAbs_FACE, faces);
    TopExp::MapShapesAndAncestors(shape, TopAbs_EDGE, TopAbs_FACE, edges);
    for (int i = 1; i <= edges.Extent(); ++i) {
        const auto edge = TopoDS::Edge(edges.FindKey(i));
        if (BRep_Tool::Degenerated(edge))
            continue;
        std::vector<Side> sides;
        bool needs_curve = false;
        const double tol = BRep_Tool::Tolerance(edge);
        for (const auto &ancestor : edges.FindFromIndex(i)) {
            const auto face = TopoDS::Face(ancestor);
            const BRepAdaptor_Surface surface(face);
            const auto type = surface.GetType();
            const auto initial = cadex_trim_discrepancy(edge, face);
            const int owner = faces.FindIndex(face);
            if (!std::isfinite(initial)) {
                if (repair)
                    reject(i, "kernel could not measure an edge-on-face relation");
                TrimEvidence unavailable{i, owner, int(type), -1, tol, -1., -1., 0.};
                report(ctx, &unavailable);
                continue;
            }
            double error = initial;
            if (initial > tol) {
                if (repair && type == GeomAbs_Cylinder &&
                    cadex_refine_cylindrical_trim(face, edge, surface.Cylinder()))
                    error = cadex_trim_discrepancy(edge, face);
                TrimEvidence event{i,   owner,   int(type), error < initial ? 1 : 0,
                                   tol, initial, error,     0.};
                report(ctx, &event);
                needs_curve |= error > tol;
            }
            if (repair && type == GeomAbs_Cylinder && !BRep_Tool::IsClosed(edge, face) &&
                BRep_Tool::SameRange(edge) && BRep_Tool::SameParameter(edge)) {
                double a, b, c, d;
                const auto curve = BRep_Tool::Curve(edge, a, b);
                const auto uv = BRep_Tool::CurveOnSurface(edge, face, c, d);
                if (!curve.IsNull() && !uv.IsNull() && a == c && b == d)
                    sides.push_back({face, owner, surface.Cylinder(), uv, initial});
            }
        }
        if (repair && needs_curve) {
            if (sides.size() != 2 || edges.FindFromIndex(i).Size() != 2 ||
                sides[0].face.IsSame(sides[1].face))
                reject(i, "requires exactly two distinct cylindrical supports");
            std::array<Side, 2> pair{sides[0], sides[1]};
            const double bound = repair_cubic(edge, i, pair, cap);
            for (const auto &side : pair) {
                TrimEvidence e{i,
                               side.index,
                               int(GeomAbs_Cylinder),
                               2,
                               tol,
                               side.initial,
                               cadex_trim_discrepancy(edge, side.face),
                               bound};
                report(ctx, &e);
            }
        }
    }
}
