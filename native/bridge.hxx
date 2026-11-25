// Internal ownership and exception boundary shared by the OCCT adapters.
#pragma once
#include <BinTools.hxx>
#include <Standard_Failure.hxx>
#include <TopExp_Explorer.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Solid.hxx>
#include <cstdio>
#include <exception>
#include <sstream>
#include <stdexcept>
#include <string>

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

inline TopoDS_Solid read_solid(const unsigned char* bytes, std::size_t length) {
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
