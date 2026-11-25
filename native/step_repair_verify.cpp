#include "step_repair.hxx"
#include <BRepAdaptor_Curve.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepBuilderAPI_MakeVertex.hxx>
#include <BRepClass_FaceClassifier.hxx>
#include <BRepExtrema_DistShapeShape.hxx>
#include <BRepTools.hxx>
#include <BRep_Tool.hxx>
#include <Precision.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Face.hxx>
#include <TopoDS_Edge.hxx>
#include <TopoDS_Vertex.hxx>
#include <algorithm>
#include <cmath>
#include <stdexcept>
#include <string>

namespace {
void verify_support(const TopoDS_Face &a, const TopoDS_Face &b, int index) {
    const BRepAdaptor_Surface sa(a), sb(b);
    // STEP is permitted to flip the orientation of a surface together with
    // its face. Restrict this repair to representations preserving both.
    bool match = sa.GetType() == sb.GetType() && a.Orientation() == b.Orientation();
    if (match && sa.GetType() == GeomAbs_Plane) {
        const auto p = sa.Plane(), q = sb.Plane();
        match = p.Axis().Direction().IsEqual(q.Axis().Direction(), 1e-10) &&
                p.Distance(q.Location()) <= 1e-8;
    } else if (match && sa.GetType() == GeomAbs_Cylinder) {
        const auto p = sa.Cylinder(), q = sb.Cylinder();
        match = p.Axis().Direction().IsEqual(q.Axis().Direction(), 1e-10) &&
                gp_Lin(p.Axis()).Distance(q.Location()) <= 1e-8 &&
                std::abs(p.Radius() - q.Radius()) <= 1e-9;
    } else
        match = false;
    if (!match)
        throw std::runtime_error("Different or unsupported analytic support at face " +
                                 std::to_string(index));
}

struct Samples {
    const TopoDS_Face &target;
    double limit;
    int count = 0;
    double maximum = 0.;
    void measure(const gp_Pnt &p) {
        // Compare to this trimmed face. Distances to its infinite support, to
        // another face, or to the target solid's interior would miss lost cuts.
        BRepExtrema_DistShapeShape distance(BRepBuilderAPI_MakeVertex(p).Vertex(), target);
        if (!distance.IsDone() || distance.NbSolution() == 0 || !std::isfinite(distance.Value()))
            throw std::runtime_error("No finite point-to-face distance during repair verification");
        maximum = std::max(maximum, distance.Value());
        if (maximum > limit)
            throw std::runtime_error("Sampled trimmed-face deviation exceeds drift cap");
        ++count;
    }
};

void sample_face(const TopoDS_Face &source, Samples &samples) {
    const BRepAdaptor_Surface surface(source);
    for (TopExp_Explorer it(source, TopAbs_EDGE); it.More(); it.Next()) {
        const auto e = TopoDS::Edge(it.Current());
        if (BRep_Tool::Degenerated(e))
            throw std::runtime_error("Degenerate repair boundary");
        BRepAdaptor_Curve curve(e);
        double a, b;
        const auto uv = BRep_Tool::CurveOnSurface(e, source, a, b);
        if (uv.IsNull())
            throw std::runtime_error("Missing boundary UV in repair verification");
        for (int i = 0; i <= 16; ++i) {
            const double f = double(i) / 16.;
            const auto p = uv->Value(a + (b - a) * f);
            samples.measure(surface.Value(p.X(), p.Y()));
            samples.measure(curve.Value(curve.FirstParameter() +
                                        (curve.LastParameter() - curve.FirstParameter()) * f));
        }
    }
    double umin, umax, vmin, vmax;
    BRepTools::UVBounds(source, umin, umax, vmin, vmax);
    for (int j = 0; j < 5; ++j)
        for (int k = 0; k < 5; ++k) {
            const gp_Pnt2d p(umin + (umax - umin) * (j + .5) / 5.,
                             vmin + (vmax - vmin) * (k + .5) / 5.);
            if (BRepClass_FaceClassifier(source, p, Precision::Confusion()).State() == TopAbs_IN)
                samples.measure(surface.Value(p.X(), p.Y()));
        }
}

void check_tolerances(const TopoDS_Shape &a, const TopoDS_Shape &b, TopAbs_ShapeEnum t) {
    NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> first, last;
    TopExp::MapShapes(a, t, first);
    TopExp::MapShapes(b, t, last);
    if (first.Extent() != last.Extent())
        throw std::runtime_error("STEP repair changed topology counts");
    for (int i = 1; i <= first.Extent(); ++i) {
        const auto tolerance = [&](const TopoDS_Shape &s) {
            if (t == TopAbs_VERTEX)
                return BRep_Tool::Tolerance(TopoDS::Vertex(s));
            if (t == TopAbs_EDGE)
                return BRep_Tool::Tolerance(TopoDS::Edge(s));
            return BRep_Tool::Tolerance(TopoDS::Face(s));
        };
        // Tolerances come from the STEP translator and may shrink. Compare
        // per ordinal and allow only floating-point noise at the previous value.
        const double old = tolerance(first(i)), value = tolerance(last(i));
        if (value > old + std::max(1e-13, old * 1e-9))
            throw std::runtime_error("Reopened STEP increases a local topology tolerance at type " +
                                     std::to_string(int(t)) + " index " + std::to_string(i) +
                                     " from " + std::to_string(old) + " to " + std::to_string(value));
    }
}
} // namespace

void cadex_compare_trims(const TopoDS_Shape &a, const TopoDS_Shape &b, double cap, double *metrics) {
    for (auto t : {TopAbs_VERTEX, TopAbs_EDGE, TopAbs_FACE})
        check_tolerances(a, b, t);
    NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> first, last;
    TopExp::MapShapes(a, TopAbs_FACE, first);
    TopExp::MapShapes(b, TopAbs_FACE, last);
    for (int i = 1; i <= first.Extent(); ++i) {
        const auto f = TopoDS::Face(first(i)), g = TopoDS::Face(last(i));
        verify_support(f, g, i);
        Samples forward{g, cap}, reverse{f, cap};
        sample_face(f, forward);
        sample_face(g, reverse);
        metrics[0] += forward.count;
        metrics[1] = std::max(metrics[1], forward.maximum);
        metrics[2] += reverse.count;
        metrics[3] = std::max(metrics[3], reverse.maximum);
    }
}
