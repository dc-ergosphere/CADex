#pragma once
#include <cstddef>

class TopoDS_Shape;

// Stable C-ABI fields shared with step_repair.rs. Indices are one-based and
// refer to the native topology of the original imported solid.
struct TrimEvidence {
    int edge, face, surface, operation;
    double tolerance, initial_error, final_error, drift_bound;
};

using TrimObserver = void (*)(void *, const TrimEvidence *);
bool cadex_refine_spline_intersections(const TopoDS_Shape &);

void cadex_analyse_trims(const TopoDS_Shape &, bool repair, double max_drift, void *context,
                         TrimObserver report);
double cadex_exchange_curve_bound(const TopoDS_Shape &, const TopoDS_Shape &);
void cadex_compare_trims(const TopoDS_Shape &, const TopoDS_Shape &, double cap, double *metrics);
