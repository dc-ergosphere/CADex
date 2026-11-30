// Safe C boundary to OCCT checks absent from cadrum's public Rust API.
#include "bridge.hxx"
#include <BOPAlgo_ArgumentAnalyzer.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepAdaptor_Curve.hxx>
#include <TopoDS_Edge.hxx>
#include <BRepCheck_Result.hxx>
#include <BRepCheck.hxx>
#include <TopExp.hxx>
#include <BRepExtrema_DistShapeShape.hxx>
#include <BRep_Tool.hxx>
#include <BRepBndLib.hxx>
#include <Bnd_Box.hxx>
#include <BRepGProp.hxx>
#include <GProp_GProps.hxx>
#include <BinTools.hxx>
#include <TopExp_Explorer.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Solid.hxx>
#include <algorithm>
#include <cmath>
#include "step_trim.hxx"
#include "step_repair.hxx"

extern "C" bool cadex_step_trim_copy(const unsigned char* bytes, std::size_t length,
                                    unsigned char method,
                                    void* output, void (*append)(void*, const char*, std::size_t),
                                    char* message, std::size_t capacity) noexcept {
    return run_occt(message, capacity, [&] {
        std::istringstream input(std::string(reinterpret_cast<const char*>(bytes), length),
                                 std::ios::in | std::ios::binary);
        TopoDS_Shape shape;
        BinTools::Read(shape, input);
        if (shape.IsNull()) throw std::runtime_error("Empty B-rep");
        if (method == 1)
            cadex_rebuild_same_parameter(shape);
        else if (method == 2) {
            cadex_refine_export_trims(shape);
            if (!cadex_refine_spline_intersections(shape))
                throw std::runtime_error("No cylinder intersection could be bounded within its source tolerance");
        } else if (!cadex_refine_export_trims(shape))
            throw std::runtime_error("No supported trim could be re-expressed within its original tolerance");
        std::ostringstream result(std::ios::out | std::ios::binary);
        BinTools::Write(shape, result);
        // The compound, its traversal order and all solid / face topology are
        // unchanged. Retain cadrum's optional indexed color trailer verbatim.
        if (input.peek() != std::char_traits<char>::eof()) result << input.rdbuf();
        const std::string encoded = result.str();
        append(output, encoded.data(), encoded.size());
    });
}

extern "C" bool cadex_topology_issues(const unsigned char* bytes, std::size_t len, void* ctx,
        void (*report)(void*,int,int,int,int,const char*), char* message, std::size_t capacity) noexcept {
    return run_occt(message,capacity,[&] {
        const auto solid=read_solid(bytes,len);
        BRepCheck_Analyzer check(solid,true,false,true);
        NCollection_IndexedMap<TopoDS_Shape,TopTools_ShapeMapHasher> maps[8];
        for(int t=TopAbs_SOLID;t<=TopAbs_VERTEX;++t)
            TopExp::MapShapes(solid,TopAbs_ShapeEnum(t),maps[t]);
        for(int t=TopAbs_SOLID;t<=TopAbs_VERTEX;++t) for(int i=1;i<=maps[t].Extent();++i) {
            const auto result=check.Result(maps[t](i));
            if(result.IsNull()) continue;
            const auto emit=[&](const auto& errors,const TopoDS_Shape& context) {
                for(auto status:errors) if(status!=BRepCheck_NoError) {
                    std::ostringstream name; BRepCheck::Print(status,name);
                    const int ct=int(context.ShapeType());
                    report(ctx,t,i,ct,maps[ct].FindIndex(context),name.str().c_str());
                }
            };
            emit(result->Status(),maps[t](i));
            for(result->InitContextIterator();result->MoreShapeInContext();result->NextShapeInContext()){
                const auto context=result->ContextualShape();
                if(!context.IsNull() && int(context.ShapeType())<=TopAbs_VERTEX && !context.IsSame(maps[t](i)))
                    emit(result->StatusOnShape(),context);
            }
        }
    });
}

extern "C" bool cadex_repair_analysis(const unsigned char* bytes, std::size_t len, bool repair,
                                      double cap, void* ctx, TrimObserver report,
                                      void (*write)(void*,const char*,std::size_t),
                                      char* message, std::size_t capacity) noexcept {
    return run_occt(message,capacity,[&] {
        std::istringstream input(std::string(reinterpret_cast<const char*>(bytes),len),
                                 std::ios::in | std::ios::binary);
        TopoDS_Shape shape;
        BinTools::Read(shape,input);
        if(shape.IsNull()) throw std::runtime_error("Empty B-rep");
        cadex_analyse_trims(shape,repair,cap,ctx,report);
        if(repair) {
            std::ostringstream output(std::ios::out | std::ios::binary);
            BinTools::Write(shape,output);
            if (input.peek()!=std::char_traits<char>::eof()) output<<input.rdbuf();
            const auto data=output.str();
            write(ctx,data.data(),data.size());
        }
    });
}

extern "C" bool cadex_repair_continuity(const unsigned char* bytes,std::size_t len,
                                        char* message,std::size_t capacity) noexcept {
    return run_occt(message,capacity,[&] {
        const auto solid=read_solid(bytes,len);
        BOPAlgo_ArgumentAnalyzer check;
        check.SetShape1(solid);
        check.ContinuityMode()=true;
        check.Perform();
        if(check.HasErrors()) throw std::runtime_error("OCCT Boolean continuity check did not finish");
        if(check.HasFaulty()){
            NCollection_IndexedMap<TopoDS_Shape,TopTools_ShapeMapHasher> edges;
            TopExp::MapShapes(solid,TopAbs_EDGE,edges);
            for(int i=1;i<=edges.Extent();++i){
                const auto edge=TopoDS::Edge(edges(i));
                if(!BRep_Tool::Degenerated(edge) && BRepAdaptor_Curve(edge).Continuity()==GeomAbs_C0)
                    throw std::runtime_error("OCCT Boolean continuity check found a C0 edge "+std::to_string(i));
            }
            throw std::runtime_error("OCCT Boolean continuity check found a C0 boundary");
        }
    });
}

extern "C" bool cadex_repair_sample(const unsigned char* a, std::size_t alen,
                                    const unsigned char* b, std::size_t blen,
                                    const unsigned char* corrected, std::size_t clen,
                                    double cap, double* metrics,
                                    char* message, std::size_t capacity) noexcept {
    return run_occt(message,capacity,[&] {
        const auto reopened=read_solid(b,blen);
        metrics[4]=cadex_exchange_curve_bound(read_solid(corrected,clen),reopened);
        cadex_compare_trims(read_solid(a,alen),reopened,cap,metrics);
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

extern "C" bool cadex_exchange_properties(const unsigned char* bytes, std::size_t length,
        double* result, char* message, std::size_t capacity) noexcept {
    return run_occt(message, capacity, [&] {
        const TopoDS_Solid solid = read_solid(bytes, length);
        GProp_GProps volume, area;
        // Use adaptive integration for trimmed faces whose parameterisation changes
        // in STEP. The ordinary quadrature estimates depend on that parameterisation.
        BRepGProp::VolumeProperties(solid, volume, 1e-10);
        BRepGProp::SurfaceProperties(solid, area, 1e-10);
        const gp_Pnt centre = volume.CentreOfMass();
        result[0]=volume.Mass(); result[1]=area.Mass();
        centre.Coord(result[2], result[3], result[4]);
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
