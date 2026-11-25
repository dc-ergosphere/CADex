// Partition a finite probe by its intersections with one trimmed B-rep.
#include "bridge.hxx"
#include <BRepClass3d_SolidClassifier.hxx>
#include <IntCurvesFace_ShapeIntersector.hxx>
#include <Precision.hxx>
#include <gp_Lin.hxx>
#include <algorithm>
#include <cmath>
#include <vector>

extern "C" bool cadex_material_line(const unsigned char* bytes, std::size_t size,
                                    const double* from, const double* to, void* output,
                                    void (*append)(void*, double, double),
                                    char* message, std::size_t capacity) noexcept {
    return run_occt(message, capacity, [&] {
        const double tol = Precision::Confusion();
        const gp_Pnt start(from[0], from[1], from[2]), end(to[0], to[1], to[2]);
        const double length = start.Distance(end);
        if (!(length > tol)) throw std::runtime_error("Material probe is shorter than CAD tolerance");
        const gp_Dir direction(gp_Vec(start, end));
        const TopoDS_Solid solid = read_solid(bytes, size);
        IntCurvesFace_ShapeIntersector hits;
        hits.Load(solid, tol);
        hits.Perform(gp_Lin(start, direction), 0., length);
        if (!hits.IsDone()) throw std::runtime_error("Material probe intersection failed");
        std::vector<double> stations = {0., length};
        for (int i = 1; i <= hits.NbPnt(); ++i) {
            const double station = hits.WParameter(i);
            if (!std::isfinite(station)) throw std::runtime_error("Nonfinite line intersection");
            if (station > tol && station < length - tol) stations.push_back(station);
        }
        std::sort(stations.begin(), stations.end());
        BRepClass3d_SolidClassifier classifier(solid);
        double previous = 0.;
        for (double station : stations) {
            if (station - previous <= tol) continue;
            classifier.Perform(start.Translated(gp_Vec(direction) * ((previous + station) / 2.)), tol);
            const auto state = classifier.State();
            if (state != TopAbs_OUT && state != TopAbs_IN)
                throw std::runtime_error("Probe follows a boundary or is unresolved; offset the probe");
            if (state == TopAbs_IN) append(output, previous, station);
            previous = station;
        }
    });
}
