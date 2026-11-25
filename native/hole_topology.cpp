// Ordered, located face/edge adjacency and strict planar face selection.
#include "bridge.hxx"
#include <BRepAdaptor_Curve.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepClass_FaceClassifier.hxx>
#include <BRepTools.hxx>
#include <BRepTools_WireExplorer.hxx>
#include <BRep_Tool.hxx>
#include <ElSLib.hxx>
#include <GCPnts_QuasiUniformDeflection.hxx>
#include <IntCurvesFace_ShapeIntersector.hxx>
#include <TopExp.hxx>
#include <TopoDS_Vertex.hxx>
#include <TopoDS_Wire.hxx>
#include <algorithm>
#include <cmath>

namespace {
struct Record {
    int kind = 0, id = 0, parent = 0, flags = 0;
    double data[16] = {};
};
using Emit = void (*)(void *, const Record *);
void point(double *out, const gp_XYZ &p) {
    out[0] = p.X();
    out[1] = p.Y();
    out[2] = p.Z();
}

int selected(const NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> &faces,
             const gp_Pnt &witness, const gp_Dir &expected) {
    int hit = 0;
    for (int i = 1; i <= faces.Extent(); ++i) {
        const auto face = TopoDS::Face(faces(i));
        const BRepAdaptor_Surface s(face);
        if (s.GetType() != GeomAbs_Plane)
            continue;
        const auto plane = s.Plane();
        auto normal = plane.Axis().Direction();
        if (!plane.Position().Direct())
            normal.Reverse();
        if (face.Orientation() == TopAbs_REVERSED)
            normal.Reverse();
        if (!normal.IsEqual(expected, 1e-7) || plane.Distance(witness) > 1e-6)
            continue;
        double u, v;
        ElSLib::Parameters(plane, witness, u, v);
        BRepClass_FaceClassifier classify(face, gp_Pnt2d(u, v), 1e-7);
        if (classify.State() == TopAbs_ON)
            throw std::runtime_error(
                "Pick the interior of a planar face, away from a trimmed boundary");
        if (classify.State() != TopAbs_IN)
            continue;
        if (hit)
            throw std::runtime_error("Ambiguous planar face witness");
        hit = i;
    }
    if (!hit)
        throw std::runtime_error(
            "No planar material face contains the witness with that outward normal");
    return hit;
}
} // namespace

extern "C" bool cadex_hole_topology(const unsigned char *bytes, std::size_t len,
                                    const double *input, void *ctx, Emit emit, char *message,
                                    std::size_t capacity) noexcept {
    return run_occt(message, capacity, [&] {
        const auto solid = read_solid(bytes, len);
        NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> faces, edges;
        TopExp::MapShapes(solid, TopAbs_FACE, faces);
        TopExp::MapShapes(solid, TopAbs_EDGE, edges);
        const gp_Pnt witness(input[0], input[1], input[2]);
        const gp_Dir expected(input[3], input[4], input[5]);
        const bool axis_query = input[6] != 0.;
        const int hit = axis_query ? 0 : selected(faces, witness, expected);
        IntCurvesFace_ShapeIntersector ray;
        ray.Load(solid, 1e-7);
        if (axis_query) {
            ray.Perform(gp_Lin(witness, expected), -Precision::Infinite(), Precision::Infinite());
            if (!ray.IsDone())
                throw std::runtime_error("Thread centreline intersection did not finish");
            for (int h = 1; h <= ray.NbPnt(); ++h) {
                Record at;
                at.kind = 6;
                at.data[0] = ray.WParameter(h);
                emit(ctx, &at);
            }
        }
        Record sel;
        sel.kind = 0;
        sel.id = hit;
        emit(ctx, &sel);
        for (int i = 1; i <= faces.Extent(); ++i) {
            const auto face = TopoDS::Face(faces(i));
            const BRepAdaptor_Surface s(face);
            Record f;
            f.kind = 1;
            f.id = i;
            f.flags = int(s.GetType());
            if (s.GetType() == GeomAbs_Plane) {
                const auto plane = s.Plane();
                auto normal = plane.Axis().Direction();
                if (!plane.Position().Direct())
                    normal.Reverse();
                if (face.Orientation() == TopAbs_REVERSED)
                    normal.Reverse();
                point(f.data, plane.Location().XYZ());
                point(f.data + 3, normal.XYZ());
            } else if (s.GetType() == GeomAbs_Cylinder || s.GetType() == GeomAbs_Cone) {
                const auto axis =
                    s.GetType() == GeomAbs_Cylinder ? s.Cylinder().Axis() : s.Cone().Axis();
                point(f.data, axis.Location().XYZ());
                point(f.data + 3, axis.Direction().XYZ());
                f.data[6] =
                    s.GetType() == GeomAbs_Cylinder ? s.Cylinder().Radius() : s.Cone().RefRadius();
                f.data[7] = s.GetType() == GeomAbs_Cone ? s.Cone().SemiAngle() : 0.;
                double u0, u1, v0, v1;
                BRepTools::UVBounds(face, u0, u1, v0, v1);
                gp_Pnt p;
                gp_Vec du, dv;
                s.D1((u0 + u1) * .5, (v0 + v1) * .5, p, du, dv);
                const gp_Vec d(axis.Direction()), delta(axis.Location(), p);
                auto normal = du.Crossed(dv);
                if (face.Orientation() == TopAbs_REVERSED)
                    normal.Reverse();
                f.data[8] = normal.Dot(delta - d * delta.Dot(d)) < 0. ? 1. : 0.;
            }
            emit(ctx, &f);
            const auto outer = BRepTools::OuterWire(face);
            int wi = 0;
            for (TopExp_Explorer it(face, TopAbs_WIRE); it.More(); it.Next()) {
                const auto wire = TopoDS::Wire(it.Current());
                Record w;
                w.kind = 2;
                w.id = ++wi;
                w.parent = i;
                w.flags = wire.IsSame(outer);
                emit(ctx, &w);
                bool measured_axis = false;
                for (BRepTools_WireExplorer walk(wire, face); walk.More(); walk.Next()) {
                    const auto edge = walk.Current();
                    Record e;
                    e.kind = 3;
                    e.id = edges.FindIndex(edge);
                    e.parent = i;
                    e.data[14] = BRep_Tool::IsClosed(edge, face) ? 1. : 0.;
                    if (BRep_Tool::Degenerated(edge)) {
                        e.flags = -1;
                        const auto vertex = TopExp::FirstVertex(edge);
                        if (vertex.IsNull())
                            throw std::runtime_error("Degenerate edge lacks a vertex");
                        const auto v = BRep_Tool::Pnt(vertex);
                        point(e.data, v.XYZ());
                        point(e.data + 3, v.XYZ());
                        emit(ctx, &e);
                        continue;
                    }
                    BRepAdaptor_Curve curve(edge);
                    const double lo = curve.FirstParameter(), hi = curve.LastParameter();
                    e.flags = int(curve.GetType());
                    point(e.data, curve.Value(lo).XYZ());
                    point(e.data + 3, curve.Value(hi).XYZ());
                    if (curve.GetType() == GeomAbs_Circle) {
                        const auto c = curve.Circle();
                        point(e.data + 6, c.Location().XYZ());
                        point(e.data + 9, c.Axis().Direction().XYZ());
                        e.data[12] = c.Radius();
                        e.data[13] = hi - lo;
                        if (i == hit && !w.flags && !measured_axis &&
                            c.Axis().Direction().IsParallel(expected, 1e-7)) {
                            // The query visits every trimmed face, including material
                            // above an otherwise legitimate opening and chamber walls
                            // beyond a breakout. Positive parameter is into the part.
                            ray.Perform(gp_Lin(c.Location(), expected.Reversed()),
                                        -Precision::Infinite(), Precision::Infinite());
                            if (!ray.IsDone())
                                throw std::runtime_error(
                                    "Hole centreline intersection did not finish");
                            for (int h = 1; h <= ray.NbPnt(); ++h) {
                                Record at;
                                at.kind = 5;
                                at.data[0] = ray.WParameter(h);
                                emit(ctx, &at);
                            }
                            measured_axis = true;
                        }
                    }
                    emit(ctx, &e);
                    if (i == hit) {
                        const bool reverse = edge.Orientation() == TopAbs_REVERSED;
                        GCPnts_QuasiUniformDeflection samples(curve, 0.025);
                        if (!samples.IsDone() || samples.NbPoints() < 2)
                            throw std::runtime_error("Cannot draw setup boundary");
                        Record vertex;
                        vertex.kind = 4;
                        for (int n = 1; n <= samples.NbPoints(); ++n) {
                            point(vertex.data,
                                  samples.Value(reverse ? samples.NbPoints() + 1 - n : n).XYZ());
                            emit(ctx, &vertex);
                        }
                    }
                }
            }
        }
    });
}
