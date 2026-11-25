// A finite ray must select its first trimmed face, including possible occluders
// of a different surface type. No persistent identifiers depend on face order.
#include "bridge.hxx"
#include <BRepAdaptor_Surface.hxx>
#include <IntCurvesFace_ShapeIntersector.hxx>
#include <Precision.hxx>
#include <gp_Lin.hxx>
#include <gp_Pln.hxx>
#include <gp_Cylinder.hxx>
#include <cmath>

struct CadexDatumHit {
    double distance, radius;
    double hit[3], outward[3], origin[3], axis[3];
    int kind;
};

extern "C" bool cadex_datum_ray(const unsigned char* bytes, std::size_t size,
                                const double* from, const double* direction, double length,
                                CadexDatumHit* dst, char* message, std::size_t capacity) noexcept {
    return run_occt(message, capacity, [&] {
        const double tolerance = Precision::Confusion();
        const gp_Pnt start(from[0], from[1], from[2]);
        const gp_Dir forward(direction[0], direction[1], direction[2]);
        IntCurvesFace_ShapeIntersector hits;
        hits.Load(read_solid(bytes, size), tolerance);
        hits.Perform(gp_Lin(start, forward), 0., length);
        if (!hits.IsDone()) throw std::runtime_error("Trimmed-face ray intersection failed");
        if (hits.NbPnt() == 0) throw std::runtime_error("Ray misses all trimmed faces in its finite range");
        int first = 1;
        for (int i = 2; i <= hits.NbPnt(); ++i)
            if (hits.WParameter(i) < hits.WParameter(first)) first = i;
        const double station = hits.WParameter(first);
        if (station <= tolerance) throw std::runtime_error("Ray starts on a face; start in free space");
        for (int i = 1; i <= hits.NbPnt(); ++i)
            if (i != first && std::abs(hits.WParameter(i) - station) <= tolerance)
                throw std::runtime_error("Ambiguous first ray hit on coincident faces or a shared edge");
        if (hits.State(first) != TopAbs_IN)
            throw std::runtime_error("Ambiguous ray hit on trimmed-face boundary; pick its interior");
        const auto& face = hits.Face(first);
        BRepAdaptor_Surface surface(face);
        gp_Pnt point;
        gp_Vec du, dv;
        surface.D1(hits.UParameter(first), hits.VParameter(first), point, du, dv);
        gp_Dir normal(du.Crossed(dv));
        if (face.Orientation() == TopAbs_REVERSED) normal.Reverse();
        if (normal.Dot(forward) >= -1e-8)
            throw std::runtime_error("Ray grazes the face or exits material; start in free space");
        dst->distance = station;
        gp_Ax1 axis;
        if (surface.GetType() == GeomAbs_Plane) {
            dst->kind = 1;
            axis = surface.Plane().Axis();
        } else if (surface.GetType() == GeomAbs_Cylinder) {
            dst->kind = 2;
            dst->radius = surface.Cylinder().Radius();
            axis = surface.Cylinder().Axis();
        } else {
            throw std::runtime_error("First ray hit is neither an analytic plane nor a cylinder");
        }
        for (int j = 0; j != 3; ++j) {
            dst->hit[j] = hits.Pnt(first).Coord(j + 1);
            dst->outward[j] = normal.Coord(j + 1);
            dst->origin[j] = axis.Location().Coord(j + 1);
            dst->axis[j] = axis.Direction().Coord(j + 1);
        }
    });
}
