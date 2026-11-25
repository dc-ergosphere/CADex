// Safe C boundary to OCCT checks absent from cadrum's public Rust API.
#include <BOPAlgo_ArgumentAnalyzer.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepExtrema_DistShapeShape.hxx>
#include <BRep_Tool.hxx>
#include <BRepBndLib.hxx>
#include <Bnd_Box.hxx>
#include <BRepGProp.hxx>
#include <GProp_GProps.hxx>
#include <BinTools.hxx>
#include <Standard_Failure.hxx>
#include <TopExp_Explorer.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Solid.hxx>
#include <algorithm>
#include <cstdio>
#include <cmath>
#include <exception>
#include <sstream>
#include <stdexcept>
#include <string>
#include "step_trim.hxx"

namespace {
template<typename Op>
bool run_occt(char* message, std::size_t capacity, Op op) noexcept {
    const auto report = [&](const char* reason) {
        std::snprintf(message, capacity, "%s", reason ? reason : "OCCT geometry failure");
        return false;
    };
    try {
        op();
        return true;
    } catch (const Standard_Failure& e) {
        return report(e.GetMessageString());
    } catch (const std::exception& e) {
        return report(e.what());
    } catch (...) {
        return report("Unknown OCCT exception");
    }
}

TopoDS_Solid read_solid(const unsigned char* bytes, std::size_t length) {
    std::istringstream input(std::string(reinterpret_cast<const char*>(bytes), length),
                             std::ios::in | std::ios::binary);
    TopoDS_Shape shape;
    BinTools::Read(shape, input);
    if (shape.IsNull()) throw std::runtime_error("Empty B-rep");
    TopExp_Explorer solids(shape, TopAbs_SOLID);
    if (!solids.More()) throw std::runtime_error("B-rep has no solid");
    const TopoDS_Solid solid = TopoDS::Solid(solids.Current());
    solids.Next();
    if (solids.More()) throw std::runtime_error("Part contains multiple solids");
    return solid;
}
}

extern "C" bool cadex_step_trim_copy(const unsigned char* bytes, std::size_t length,
                                    void* output, void (*append)(void*, const char*, std::size_t),
                                    char* message, std::size_t capacity) noexcept {
    return run_occt(message, capacity, [&] {
        std::istringstream input(std::string(reinterpret_cast<const char*>(bytes), length),
                                 std::ios::in | std::ios::binary);
        TopoDS_Shape shape;
        BinTools::Read(shape, input);
        if (shape.IsNull() || !cadex_refine_cylindrical_trims(shape))
            throw std::runtime_error("No cylindrical trim could be re-expressed within its original tolerance");
        std::ostringstream result(std::ios::out | std::ios::binary);
        BinTools::Write(shape, result);
        // The compound, its traversal order and all solid / face topology are
        // unchanged. Retain cadrum's optional indexed color trailer verbatim.
        if (input.peek() != std::char_traits<char>::eof()) result << input.rdbuf();
        const std::string encoded = result.str();
        append(output, encoded.data(), encoded.size());
    });
}

extern "C" bool cadex_check_brep(const unsigned char* bytes, std::size_t length,
                                char* message, std::size_t capacity) noexcept {
    return run_occt(message, capacity, [&] {
        const TopoDS_Solid solid = read_solid(bytes,length);
        TopExp_Explorer shells(solid, TopAbs_SHELL);
        if (!shells.More()) throw std::runtime_error("Solid has no boundary shell");
        for (; shells.More(); shells.Next()) {
            if (!BRep_Tool::IsClosed(shells.Current())) throw std::runtime_error("Solid has an open boundary shell");
        }
        BRepCheck_Analyzer topology(solid, true, false, true);
        if (!topology.IsValid()) throw std::runtime_error("BRepCheck found invalid topology or trimmed geometry");
        GProp_GProps properties;
        BRepGProp::VolumeProperties(solid,properties);
        if (!std::isfinite(properties.Mass()) || properties.Mass() <= 0)
            throw std::runtime_error("Invalid oriented solid volume");
        BOPAlgo_ArgumentAnalyzer interferences;
        interferences.SetShape1(solid);
        interferences.SelfInterMode() = true;
        interferences.StopOnFirstFaulty() = true;
        interferences.Perform();
        if (interferences.HasErrors()) throw std::runtime_error("OCCT self-interference check failed to complete");
        if (interferences.HasFaulty()) throw std::runtime_error("Solid contains self-intersecting geometry");
    });
}

extern "C" bool cadex_distance(const unsigned char* a, std::size_t a_len,
                              const unsigned char* b, std::size_t b_len,
                              double* result, char* message, std::size_t capacity) noexcept {
    return run_occt(message,capacity,[&] {
        BRepExtrema_DistShapeShape measure(read_solid(a,a_len),read_solid(b,b_len));
        if (!measure.IsDone() || measure.NbSolution() == 0) throw std::runtime_error("No minimum-distance solution");
        result[0] = measure.Value();
        const gp_Pnt& p = measure.PointOnShape1(1);
        const gp_Pnt& q = measure.PointOnShape2(1);
        p.Coord(result[1], result[2], result[3]);
        q.Coord(result[4], result[5], result[6]);
    });
}

extern "C" bool cadex_topology_tolerance(const unsigned char* bytes, std::size_t length,
                                         double* tolerance, char* message, std::size_t capacity) noexcept {
    return run_occt(message, capacity, [&] {
        const TopoDS_Solid solid = read_solid(bytes, length);
        *tolerance = std::max({BRep_Tool::MaxTolerance(solid, TopAbs_VERTEX),
                               BRep_Tool::MaxTolerance(solid, TopAbs_EDGE),
                               BRep_Tool::MaxTolerance(solid, TopAbs_FACE)});
    });
}

extern "C" bool cadex_optimal_bounds(const unsigned char* bytes, std::size_t length,
                                    double* bounds, char* message, std::size_t capacity) noexcept {
    return run_occt(message, capacity, [&] {
        Bnd_Box box;
        BRepBndLib::AddOptimal(read_solid(bytes, length), box, false, false);
        if (box.IsVoid() || box.IsOpen()) throw std::runtime_error("Unbounded CAD solid");
        box.Get(bounds[0], bounds[1], bounds[2], bounds[3], bounds[4], bounds[5]);
    });
}

// Curve endpoints and mesh vertices can differ from the toleranced topological
// vertex on imported B-reps. Return the actual OCCT vertex location.
extern "C" bool cadex_vertices(const unsigned char* bytes, std::size_t length,
                              void* output, void (*append)(void*, double, double, double),
                              char* message, std::size_t capacity) noexcept {
    return run_occt(message, capacity, [&] {
        const TopoDS_Solid solid = read_solid(bytes, length);
        for (TopExp_Explorer it(solid, TopAbs_VERTEX); it.More(); it.Next()) {
            const gp_Pnt p = BRep_Tool::Pnt(TopoDS::Vertex(it.Current()));
            append(output, p.X(), p.Y(), p.Z());
        }
    });
}
