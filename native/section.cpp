// Plane/solid Booleans and ordered wire queries missing from cadrum's Rust API.
#include "bridge.hxx"
#include <BRepAdaptor_Curve.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepAlgoAPI_Common.hxx>
#include <BRepAlgoAPI_Cut.hxx>
#include <BRepAlgoAPI_Fuse.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepExtrema_DistShapeShape.hxx>
#include <BRepGProp.hxx>
#include <BRepTools.hxx>
#include <BRepTools_WireExplorer.hxx>
#include <BRep_Tool.hxx>
#include <GCPnts_QuasiUniformDeflection.hxx>
#include <GProp_GProps.hxx>
#include <Precision.hxx>
#include <TopoDS_Wire.hxx>
#include <algorithm>
#include <array>
#include <cmath>
#include <gp_Ax3.hxx>
#include <gp_Circ.hxx>
#include <gp_Pln.hxx>
#include <vector>

namespace {
struct Input {
    const unsigned char *bytes;
    std::size_t length;
};
struct Event {
    int kind;
    std::size_t scope;
    double data[6];
};
using Emitter = void (*)(void *, const Event *);
using Shapes = std::vector<TopoDS_Shape>;
enum EventKind { Scope, Region, Loop, Segment, Circle, Linearized };

template <class Operation> TopoDS_Shape boolean(const Shapes &operands) {
    if (operands.size() < 2)
        throw std::runtime_error("Missing section Boolean operand");
    NCollection_List<TopoDS_Shape> arguments, tools;
    arguments.Append(operands.front());
    for (std::size_t i = 1; i < operands.size(); ++i)
        tools.Append(operands[i]);
    Operation op;
    op.SetArguments(arguments);
    op.SetTools(tools);
    op.SetNonDestructive(true);
    op.Build();
    if (!op.IsDone() || op.HasErrors()) {
        std::ostringstream errors;
        op.DumpErrors(errors);
        throw std::runtime_error("Section Boolean failed: " + errors.str());
    }
    op.SimplifyResult(true, true);
    return op.Shape();
}

double area(const TopoDS_Shape &s) {
    GProp_GProps prop;
    BRepGProp::SurfaceProperties(s, prop, 1e-10);
    return std::abs(prop.Mass());
}

struct Plane {
    gp_Ax3 axes;
    gp_Pln plane;
    TopoDS_Face mask;
    double chord;
    explicit Plane(const double *f)
        : axes(gp_Pnt(f[0], f[1], f[2]), gp_Dir(f[6], f[7], f[8]), gp_Dir(f[3], f[4], f[5])),
          plane(axes), mask(BRepBuilderAPI_MakeFace(plane, f[9], f[10], f[11], f[12]).Face()),
          chord(f[13]) {}
    std::array<double, 2> uv(const gp_Pnt &p) const {
        const gp_Vec v(axes.Location(), p);
        return {v.Dot(gp_Vec(axes.XDirection())), v.Dot(gp_Vec(axes.YDirection()))};
    }
};

struct Output {
    void *context;
    Emitter emit;
    std::size_t scope;
    void put(int kind, double a = 0., double b = 0., double c = 0., double d = 0., double e = 0.) const {
        const Event item{kind, scope, {a, b, c, d, e, 0.}};
        emit(context, &item);
    }
    void segment(const Plane &p, const gp_Pnt &a, const gp_Pnt &b, double bulge = 0.) const {
        const auto start = p.uv(a), end = p.uv(b);
        put(Segment, start[0], start[1], end[0], end[1], bulge);
    }
};

void emit_edge(const TopoDS_Edge &edge, const Plane &p, const Output &out) {
    if (BRep_Tool::Degenerated(edge))
        return;
    BRepAdaptor_Curve curve(edge);
    const bool reverse = edge.Orientation() == TopAbs_REVERSED;
    const double first = curve.FirstParameter(), last = curve.LastParameter();
    const gp_Pnt a = curve.Value(reverse ? last : first), b = curve.Value(reverse ? first : last);
    if (curve.GetType() == GeomAbs_Line) {
        out.segment(p, a, b);
    } else if (curve.GetType() == GeomAbs_Circle) {
        const gp_Circ circle = curve.Circle();
        const double sweep = last - first;
        if (std::abs(sweep - 2. * std::acos(-1.)) < 1e-10) {
            const auto center = p.uv(circle.Location());
            out.put(Circle, center[0], center[1], circle.Radius());
        } else {
            const bool negative = circle.Axis().Direction().Dot(p.axes.Direction()) < 0.;
            const double signed_angle = (negative != reverse) ? -sweep : sweep;
            out.segment(p, a, b, std::tan(signed_angle / 4.));
        }
    } else {
        // Keep the native face/loop area independent of DXF discretization.
        GCPnts_QuasiUniformDeflection points(curve, p.chord, first, last, GeomAbs_C0);
        if (!points.IsDone() || points.NbPoints() < 2)
            throw std::runtime_error("Unable to approximate section curve");
        out.put(Linearized);
        gp_Pnt previous = a;
        for (int i = 2; i <= points.NbPoints(); ++i) {
            const gp_Pnt next =
                i == points.NbPoints() ? b : points.Value(reverse ? points.NbPoints() + 1 - i : i);
            out.segment(p, previous, next);
            previous = next;
        }
    }
}

void emit_faces(const TopoDS_Shape &sections, const Plane &p, const Output &out) {
    for (TopExp_Explorer faces(sections, TopAbs_FACE); faces.More(); faces.Next()) {
        const TopoDS_Face face = TopoDS::Face(faces.Current().Oriented(TopAbs_FORWARD));
        GProp_GProps prop;
        BRepGProp::SurfaceProperties(face, prop, 1e-10);
        const auto center = p.uv(prop.CentreOfMass());
        out.put(Region, std::abs(prop.Mass()), center[0], center[1]);
        const TopoDS_Wire outer = BRepTools::OuterWire(face);
        for (TopExp_Explorer wires(face, TopAbs_WIRE); wires.More(); wires.Next()) {
            const TopoDS_Wire wire = TopoDS::Wire(wires.Current());
            BRepBuilderAPI_MakeFace bounded(p.plane, wire, true);
            if (!bounded.IsDone())
                throw std::runtime_error("Cannot measure section wire");
            GProp_GProps length;
            BRepGProp::LinearProperties(wire, length);
            out.put(Loop, wire.IsSame(outer) ? 1. : 0., area(bounded.Face()), length.Mass());
            for (BRepTools_WireExplorer it(wire, face); it.More(); it.Next())
                emit_edge(it.Current(), p, out);
        }
    }
}

void section_solid(const TopoDS_Solid &solid, const Plane &p, const Output &out, Shapes &filled) {
    const TopoDS_Shape closed = boolean<BRepAlgoAPI_Common>({solid, p.mask});
    Shapes to_cut{closed};
    double boundary_area = 0.;
    for (TopExp_Explorer it(solid, TopAbs_FACE); it.More(); it.Next()) {
        const TopoDS_Face face = TopoDS::Face(it.Current());
        const BRepAdaptor_Surface surface(face);
        if (surface.GetType() == GeomAbs_Plane) {
            const auto plane = surface.Plane();
            if (!plane.Axis().Direction().IsParallel(p.axes.Direction(), Precision::Angular()) ||
                p.plane.Distance(plane.Location()) > Precision::Confusion())
                continue;
            to_cut.push_back(face);
            boundary_area += area(face);
        } else if (surface.GetType() != GeomAbs_Cylinder && surface.GetType() != GeomAbs_Cone &&
                   surface.GetType() != GeomAbs_Sphere && surface.GetType() != GeomAbs_Torus) {
            // A trimmed spline, offset or revolution surface can represent a
            // planar patch. Ask the kernel for same-domain faces on the mask.
            const auto overlap = boolean<BRepAlgoAPI_Common>({face, p.mask});
            for (TopExp_Explorer patches(overlap, TopAbs_FACE); patches.More(); patches.Next()) {
                to_cut.push_back(patches.Current());
                boundary_area += area(patches.Current());
            }
        }
    }
    const bool has_closed = TopExp_Explorer(closed, TopAbs_FACE).More();
    bool contact = has_closed || boundary_area > 0.;
    if (!contact) {
        BRepExtrema_DistShapeShape distance(solid, p.mask);
        if (!distance.IsDone())
            throw std::runtime_error("Cannot resolve section contact");
        contact = distance.Value() <= Precision::Confusion();
    }
    const double tolerance = std::max(
        {Precision::Confusion(), BRep_Tool::MaxTolerance(solid, TopAbs_VERTEX),
         BRep_Tool::MaxTolerance(solid, TopAbs_EDGE), BRep_Tool::MaxTolerance(solid, TopAbs_FACE)});
    out.put(Scope, boundary_area, contact ? 1. : 0., tolerance);
    if (!has_closed)
        return;
    const TopoDS_Shape cut = to_cut.size() == 1 ? closed : boolean<BRepAlgoAPI_Cut>(to_cut);
    emit_faces(cut, p, out);
    for (TopExp_Explorer faces(cut, TopAbs_FACE); faces.More(); faces.Next())
        filled.push_back(faces.Current());
}
} // namespace

extern "C" bool cadex_sections(const Input *inputs, std::size_t count, const double *frame,
                               void *context, Emitter emit, std::size_t *failed_scope, char *message,
                               std::size_t capacity) noexcept {
    return run_occt(message, capacity, [&] {
        const Plane p(frame);
        Shapes filled;
        for (std::size_t i = 0; i < count; ++i) {
            *failed_scope = i;
            const Output out{context, emit, i};
            if (inputs[i].length == 0) {
                out.put(Scope);
                continue;
            }
            section_solid(read_solid(inputs[i].bytes, inputs[i].length), p, out, filled);
        }
        *failed_scope = count;
        const Output total{context, emit, count};
        total.put(Scope);
        if (!filled.empty()) {
            const TopoDS_Shape united =
                filled.size() == 1 ? filled.front() : boolean<BRepAlgoAPI_Fuse>(filled);
            emit_faces(united, p, total);
        }
    });
}
