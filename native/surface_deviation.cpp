#include "bridge.hxx"
#include <BRepAdaptor_Curve.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepBuilderAPI_MakeVertex.hxx>
#include <BRepClass_FaceClassifier.hxx>
#include <BRepExtrema_DistShapeShape.hxx>
#include <BRepTools.hxx>
#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <Precision.hxx>
#include <TopExp.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Edge.hxx>
#include <TopoDS_Face.hxx>
#include <TopoDS_Vertex.hxx>
#include <cmath>
#include <cstdint>

namespace {
struct DirectionResult {
    std::uint64_t vertices, edge_points, face_points, faces, faces_without_grid_points;
    double maximum, mean, rms, deflection, source[3], target[3];
    std::uint32_t worst_kind, worst_index;
};

void sample_boundary(const TopoDS_Shape& original,const TopoDS_Shape& other,
                     unsigned grid,unsigned intervals,DirectionResult& r) {
    // A vertex inside a solid can have solid distance zero. The target here
    // is exclusively the union of trimmed faces, including their boundaries.
    BRep_Builder builder;
    TopoDS_Compound boundary;
    builder.MakeCompound(boundary);
    for (TopExp_Explorer it(other,TopAbs_FACE);it.More();it.Next())
        builder.Add(boundary,it.Current());
    BRepExtrema_DistShapeShape distance;
    distance.SetDeflection(Precision::Confusion());
    distance.LoadS2(boundary);
    r={};
    r.deflection=Precision::Confusion();
    double sum=0.,square_sum=0.;
    const auto measure=[&](const gp_Pnt& p, unsigned kind, unsigned index) {
        distance.LoadS1(BRepBuilderAPI_MakeVertex(p).Vertex());
        if (!distance.Perform() || distance.NbSolution()<1 || !std::isfinite(distance.Value()))
            throw std::runtime_error("Could not measure a sample against the trimmed target boundary");
        const double d=distance.Value();
        if (r.worst_kind==0 || d>r.maximum) {
            const auto q=distance.PointOnShape2(1);
            r.maximum=d;
            p.Coord(r.source[0],r.source[1],r.source[2]);
            q.Coord(r.target[0],r.target[1],r.target[2]);
            r.worst_kind=kind;
            r.worst_index=index;
        }
        sum+=d;
        square_sum+=d*d;
    };
    NCollection_IndexedMap<TopoDS_Shape,TopTools_ShapeMapHasher> vertices,edges,faces;
    TopExp::MapShapes(original,TopAbs_VERTEX,vertices);
    TopExp::MapShapes(original,TopAbs_EDGE,edges);
    TopExp::MapShapes(original,TopAbs_FACE,faces);
    for (int i=1;i<=vertices.Extent();++i) {
        measure(BRep_Tool::Pnt(TopoDS::Vertex(vertices(i))),1,i);
        ++r.vertices;
    }
    for (int i=1;i<=edges.Extent();++i) {
        const auto edge=TopoDS::Edge(edges(i));
        if (BRep_Tool::Degenerated(edge)) continue;
        BRepAdaptor_Curve curve(edge);
        const double lo=curve.FirstParameter(),hi=curve.LastParameter();
        for (unsigned j=1;j<intervals;++j) {
            measure(curve.Value(lo+(hi-lo)*(double(j)/intervals)),2,i);
            ++r.edge_points;
        }
    }
    for (int i=1;i<=faces.Extent();++i) {
        const auto face=TopoDS::Face(faces(i));
        BRepAdaptor_Surface surface(face);
        double u0,u1,v0,v1;
        BRepTools::UVBounds(face,u0,u1,v0,v1);
        const auto initial=r.face_points;
        for (unsigned j=0;j<grid;++j)
            for (unsigned k=0;k<grid;++k) {
                gp_Pnt2d p(u0+(u1-u0)*((j+.5)/grid),v0+(v1-v0)*((k+.5)/grid));
                if (BRepClass_FaceClassifier(face,p,Precision::Confusion()).State()!=TopAbs_IN)
                    continue;
                measure(surface.Value(p.X(),p.Y()),3,i);
                ++r.face_points;
            }
        if (r.face_points==initial) ++r.faces_without_grid_points;
    }
    r.faces=faces.Extent();
    const double count=double(r.vertices+r.edge_points+r.face_points);
    if (count==0.) throw std::runtime_error("Source boundary has no measurable samples");
    r.mean=sum/count;
    r.rms=std::sqrt(square_sum/count);
}
}

extern "C" bool cadex_surface_deviation(const unsigned char* first,std::size_t first_size,
    const unsigned char* second,std::size_t second_size,std::uint16_t grid,std::uint16_t intervals,
    DirectionResult* result,char* message,std::size_t capacity) noexcept {
    return run_occt(message,capacity,[&] {
        if (!grid || !intervals) throw std::runtime_error("Sampling subdivisions must be positive");
        auto a=read_solid(first,first_size),b=read_solid(second,second_size);
        sample_boundary(a,b,grid,intervals,result[0]);
        sample_boundary(b,a,grid,intervals,result[1]);
    });
}
