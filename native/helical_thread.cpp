// A screw surface carries every point of the axial tool profile through a
// rotation and an axial advance. Clip its parameter polygon at the two end
// planes before sewing, so building a long screw needs no per-tooth booleans.
#include "bridge.hxx"
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_MakeSolid.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepBuilderAPI_Sewing.hxx>
#include <BRepLib.hxx>
#include <GCE2d_MakeSegment.hxx>
#include <Geom_BSplineSurface.hxx>
#include <Geom_CylindricalSurface.hxx>
#include <TopoDS_Edge.hxx>
#include <TopoDS_Face.hxx>
#include <TopoDS_Shell.hxx>
#include <TopoDS_Wire.hxx>
#include <gp_Pln.hxx>
#include <algorithm>
#include <array>
#include <cmath>
#include <complex>
#include <limits>
#include <vector>

namespace {
constexpr double tau = 6.28318530717958647692528677;
constexpr double sewing_tolerance = 2e-6;

// The two boundary helices use seventh-degree Hermite interpolation. Angular
// position and its first three derivatives match at both ends. The error of
// each circular coordinate is bounded by radius * angle^8 / (256 * 8!).
// Axial position and the straight line joining the two helices are exact.
occ::handle<Geom_BSplineSurface> flank(double r0, double r1, double z0, double z1,
                                      double pitch) {
    constexpr int degree = 7;
    const double radius = std::max(r0, r1);
    const double max_angle = std::pow(5e-8 * 256. * 40320. / radius, 1. / 8.);
    const int spans = std::max(8, int(std::ceil(tau / max_angle)));
    NCollection_Array2<gp_Pnt> poles(1, spans * degree + 1, 1, 2);
    NCollection_Array1<double> uk(1, spans + 1), vk(1, 2);
    NCollection_Array1<int> um(1, spans + 1), vm(1, 2);
    vk(1) = 0.; vk(2) = 1.; vm(1) = vm(2) = 2;
    const double h = tau / spans;
    for (int s = 0; s <= spans; ++s) {
        uk(s + 1) = s * h;
        um(s + 1) = s == 0 || s == spans ? degree + 1 : degree;
    }
    for (int s = 0; s < spans; ++s) {
        std::array<std::complex<double>, degree + 1> xy;
        for (int end = 0; end < 2; ++end) {
            const auto a = std::polar(1., (s + end) * h);
            const std::complex<double> d(0., end ? -h : h);
            const auto d1 = a * d / 7.;
            const auto d2 = a * d * d / 42.;
            const auto d3 = a * d * d * d / 210.;
            const int first = end ? degree : 0, sign = end ? -1 : 1;
            xy[first] = a;
            xy[first + sign] = a + d1;
            xy[first + 2 * sign] = a + 2. * d1 + d2;
            xy[first + 3 * sign] = a + 3. * d1 + 3. * d2 + d3;
        }
        for (int j = 0; j <= degree; ++j) {
            const int k = s * degree + j + 1;
            const double rise = pitch * (s + double(j) / degree) / spans;
            poles(k, 1) = gp_Pnt(r0 * xy[j].real(), r0 * xy[j].imag(), z0 + rise);
            poles(k, 2) = gp_Pnt(r1 * xy[j].real(), r1 * xy[j].imag(), z1 + rise);
        }
    }
    occ::handle<Geom_BSplineSurface> surface =
        new Geom_BSplineSurface(poles, uk, vk, um, vm, degree, 1);
    // Express the matched derivatives in the knot multiplicities as well.
    for (int k = spans; k >= 2; --k)
        surface->RemoveUKnot(k, degree - 3, 1e-9);
    return surface;
}

struct UV { double angle, fraction; };
struct Strip {
    double r0, r1, z0, z1, pitch;
    double axial(UV q) const { return z0 + (z1 - z0) * q.fraction + pitch * q.angle / tau; }
};

std::vector<UV> clip(const Strip& strip, const std::vector<UV>& polygon, double z, double sign) {
    std::vector<UV> out;
    if (polygon.empty()) return out;
    UV previous = polygon.back();
    for (const auto current : polygon) {
        const double a = sign * (strip.axial(previous) - z);
        const double b = sign * (strip.axial(current) - z);
        if ((a < 0.) != (b < 0.)) {
            const double t = a / (a - b);
            out.push_back({previous.angle + t * (current.angle - previous.angle),
                           previous.fraction + t * (current.fraction - previous.fraction)});
        }
        if (b >= 0.) out.push_back(current);
        previous = current;
    }
    return out;
}

void add_strip(const Strip& strip, double length, BRepBuilderAPI_Sewing& sew,
               NCollection_List<TopoDS_Shape> (&caps)[2]) {
    if (strip.z1 + strip.pitch <= 0. || strip.z0 >= length) return;
    auto polygon = clip(strip, {{0.,0.},{tau,0.},{tau,1.},{0.,1.}}, 0., 1.);
    polygon = clip(strip, polygon, length, -1.);
    if (polygon.size() < 3) return;
    const bool cylinder = strip.r0 == strip.r1;
    occ::handle<Geom_Surface> surface;
    if (cylinder)
        surface = new Geom_CylindricalSurface(gp_Ax3(gp::XOY()), strip.r0);
    else
        surface = flank(strip.r0, strip.r1, strip.z0, strip.z1, strip.pitch);
    const auto uv = [&](UV q) {
        return gp_Pnt2d(q.angle, cylinder ? strip.axial(q) : q.fraction);
    };
    BRepBuilderAPI_MakeWire wire;
    for (size_t i = 0; i < polygon.size(); ++i) {
        const auto a = polygon[i], b = polygon[(i + 1) % polygon.size()];
        if (uv(a).Distance(uv(b)) < 1e-10) continue;
        TopoDS_Edge edge = BRepBuilderAPI_MakeEdge(GCE2d_MakeSegment(uv(a), uv(b)).Value(), surface);
        if (!BRepLib::BuildCurves3d(edge, 1e-8, GeomAbs_C2, 12, 64))
            throw std::runtime_error("Could not construct a helical boundary curve");
        wire.Add(edge);
        if (std::abs(strip.axial(a)) < 1e-9 && std::abs(strip.axial(b)) < 1e-9)
            caps[0].Append(edge);
        if (std::abs(strip.axial(a)-length) < 1e-9 && std::abs(strip.axial(b)-length) < 1e-9)
            caps[1].Append(edge);
    }
    sew.Add(BRepBuilderAPI_MakeFace(surface, wire.Wire(), true));
}
}

extern "C" bool cadex_helical_thread(double major, double minor, double pitch, double length,
                                     double crest, double root, void* ctx,
                                     void (*append)(void*, const char*, std::size_t),
                                     char* message, std::size_t capacity) noexcept {
    return run_occt(message, capacity, [&] {
        if (!std::isfinite(major + minor + pitch + length + crest + root)
            || !(major > minor && minor > 0. && pitch > 0. && length > 0.
                 && crest >= 0. && root >= 0. && crest + root < pitch))
            throw std::runtime_error("Invalid helical thread profile or axial length");
        if (length / pitch > 1000.)
            throw std::runtime_error("Helical thread exceeds 1000 turns");
        // The requested sewing tolerance must be representable on each axis.
        // This also keeps the angular interpolation span count in integer range.
        if (std::max(major, length) * std::numeric_limits<double>::epsilon() > sewing_tolerance)
            throw std::runtime_error("Thread dimensions exceed coordinate precision at the sewing tolerance");
        BRepBuilderAPI_Sewing sew(sewing_tolerance);
        NCollection_List<TopoDS_Shape> caps[2];
        const double flank_width = (pitch - crest - root) / 2.;
        const double z[5] = {-crest / 2., crest / 2., crest / 2. + flank_width,
                             crest / 2. + flank_width + root, pitch - crest / 2.};
        const double radii[5] = {major, major, minor, minor, major};
        for (int turn = -2; turn <= int(std::ceil(length / pitch)) + 1; ++turn) {
            for (int k = 0; k < 4; ++k) {
                if (z[k+1] == z[k]) continue;
                add_strip({radii[k], radii[k+1], turn * pitch + z[k], turn * pitch + z[k+1], pitch},
                          length, sew, caps);
            }
        }
        for (int end = 0; end < 2; ++end) {
            BRepBuilderAPI_MakeWire wire;
            wire.Add(caps[end]);
            if (!wire.IsDone() || !wire.Wire().Closed()) throw std::runtime_error("Open thread end contour");
            sew.Add(BRepBuilderAPI_MakeFace(gp_Pln(gp_Pnt(0,0,end * length), gp::DZ()), wire.Wire()));
        }
        sew.Perform();
        const auto& result = sew.SewedShape();
        if (sew.NbFreeEdges() || result.ShapeType() != TopAbs_SHELL)
            throw std::runtime_error("Open helical thread shell");
        TopoDS_Solid solid = BRepBuilderAPI_MakeSolid(TopoDS::Shell(result)).Solid();
        if (!BRepLib::OrientClosedSolid(solid)) throw std::runtime_error("Cannot orient thread solid");
        std::ostringstream output(std::ios::out | std::ios::binary);
        BinTools::Write(solid, output);
        const auto data = output.str();
        append(ctx, data.data(), data.size());
    });
}
