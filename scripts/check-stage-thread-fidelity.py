"""Inspect issued X60 STEP geometry using FreeCAD's Python and OCCT.

Read the installed home and fractional assemblies. Profile dimensions are taken
from native axial sections of the thread faces. A reversed rotary-joint sign
must place an open ball inside both real solids at the fractional pose.

Example: python check-stage-thread-fidelity.py HOME.step FRACTIONAL.step report.json
    --x 30.25 --y 19.375 [--parts-directory ISSUED_MODELS]
"""

import argparse
import bisect
import hashlib
import json
import math
import statistics
import subprocess
from pathlib import Path

import FreeCAD as App
import Part


V = App.Vector
PITCH = 1.0
ANGULAR_STATIONS = (17, 107)
SECTION_DEFLECTION = 0.0002
MALE_RADII = (2.39, 2.97)
FEMALE_RADII = (2.50, 3.04)


def near(value, target, tol, label):
    if not math.isfinite(value) or abs(value - target) > tol:
        raise ValueError(f"{label}: measured {value:.7f}, expected {target:.7f} +/- {tol}")
    return value


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def solid_with_extents(solids, target):
    matches = []
    for solid in solids:
        box = solid.BoundBox
        extents = (box.XLength, box.YLength, box.ZLength)
        if all(abs(d - e) < 0.002 for d, e in zip(extents, target)):
            matches.append(solid)
    require(len(matches) == 1, f"expected one installed solid with extents {target}, found {len(matches)}")
    return matches[0]


class Frame:
    def __init__(self, axis_name, x_position):
        if axis_name == "X":
            self.origin, self.axis, self.u = V(0, 0, 21), V(1, 0, 0), V(0, 1, 0)
            self.spindle_extents, self.carrier_extents = (137.5, 28, 28), (32, 64, 26)
            self.land = (12.0, 107.0)
        else:
            self.origin, self.axis, self.u = V(30 + x_position, -50, 55), V(0, 1, 0), V(-1, 0, 0)
            self.spindle_extents, self.carrier_extents = (28, 117.5, 28), (64, 32, 26)
            self.land = (12.0, 87.0)
        self.v = self.axis.cross(self.u)

    def radial(self, degrees):
        a = math.radians(degrees)
        return self.u * math.cos(a) + self.v * math.sin(a)

    def point(self, axial, degrees, radius):
        return self.origin + self.axis * axial + self.radial(degrees) * radius


class Profile:
    """Single-valued positive-radius contour cut by an axial half-plane."""

    def __init__(self, solid, frame, angle, low, high):
        radial = frame.radial(angle)
        corners = [frame.point(s, angle, r) for s, r in
                   [(low, 2.12), (high, 2.12), (high, 3.54), (low, 3.54), (low, 2.12)]]
        section = solid.section(Part.Face(Part.makePolygon(corners)))
        self.segments = []
        for edge in section.Edges:
            points = [(p - frame.origin) for p in edge.discretize(Deflection=SECTION_DEFLECTION)]
            points = [(p.dot(frame.axis), p.dot(radial)) for p in points]
            for a, b in zip(points, points[1:]):
                (s0, r0), (s1, r1) = sorted((a, b))
                if s1 - s0 > 1e-7:
                    self.segments.append((s0, s1, r0, r1))
        self.segments.sort()
        require(self.segments, f"no native section profile at {angle} degrees")
        self.starts = [s[0] for s in self.segments]

    def at(self, axial):
        idx = max(0, bisect.bisect_right(self.starts, axial) - 1)
        left, right, r0, r1 = self.segments[idx]
        require(left - 0.0001 <= axial <= right + 0.0001, f"open thread contour at {axial} mm")
        return r0 + (r1 - r0) * (axial - left) / (right - left)

    def crossings(self, level, low, high, upward):
        result = []
        for s0, s1, r0, r1 in self.segments:
            if (r1 > r0) == upward and min(r0, r1) <= level < max(r0, r1):
                s = s0 + (level - r0) * (s1 - s0) / (r1 - r0)
                if low < s < high:
                    result.append(s)
        return sorted(result)

    def metrology(self, radii, low, high):
        valley, crest = radii
        depth = crest - valley
        knots = [r for s0, s1, r0, r1 in self.segments
                 for s, r in ((s0, r0), (s1, r1)) if low < s < high]
        require(knots, "no samples inside the working thread")
        near(min(knots), valley, 0.004, "minor radius")
        near(max(knots), crest, 0.004, "major radius")
        mid = valley + 0.5 * depth
        up = self.crossings(mid, low, high, True)
        down = self.crossings(mid, low, high, False)
        require(len(up) >= math.floor(high - low) - 1, "missing active thread turns")
        periods = [b - a for a, b in zip(up, up[1:])]
        angles = []
        for direction in (True, False):
            first = self.crossings(valley + depth * .25, low, high, direction)
            second = self.crossings(valley + depth * .75, low, high, direction)
            for s in first[1:-1]:
                width = min(abs(s - t) for t in second)
                angles.append(math.degrees(math.atan2(0.5 * depth, width)))
        require(angles and periods, "too few measurable flanks")
        for angle in angles:
            near(angle, 60, .7, "axial-section flank angle to thread axis")
        for period in periods:
            near(period, PITCH, .003, "axial thread pitch")
        slope = math.tan(math.radians(statistics.median(angles)))
        crests = []
        roots = []
        for s in up[:-1]:
            end = next(t for t in down if t > s)
            extrapolated = end - s - depth / slope
            near(extrapolated, .125, .006, "crest flat")
            crests.append(extrapolated)
        for s in down[:-1]:
            end = next(t for t in up if t > s)
            extrapolated = end - s - depth / slope
            near(extrapolated, PITCH - .125 - 2 * depth / math.sqrt(3), .006, "root flat")
            roots.append(extrapolated)
        return {"major_diameter_mm": 2 * max(knots), "minor_diameter_mm": 2 * min(knots),
                "pitch_range_mm": [min(periods), max(periods)],
                "flank_angle_range_deg": [min(angles), max(angles)],
                "median_crest_flat_mm": statistics.median(crests), "median_root_flat_mm": statistics.median(roots),
                "rising_pitch_radius_crossings": len(up)}, up


def relief_bounds(solid, frame, radii, target):
    """Locate the two cylindrical runout faces terminating the working land."""
    measured = []
    for index, (radius, expected) in enumerate(zip(radii, target)):
        ends = []
        for face in solid.Faces:
            surf = face.Surface
            if not isinstance(surf, Part.Cylinder) or abs(surf.Radius - radius) > 0.001:
                continue
            offset = surf.Center - frame.origin
            if abs(surf.Axis.dot(frame.axis)) < .999999 or offset.cross(frame.axis).Length > 0.001:
                continue
            stations = [(v.Point - frame.origin).dot(frame.axis) for v in face.Vertexes]
            if stations:
                ends.append((max if index == 0 else min)(stations))
        require(ends, f"missing coaxial relief bore/journal at radius {radius}")
        measured.append(near(min(ends, key=lambda s: abs(s - expected)), expected, .002, "relief termination"))
    return measured


def rotation_marker(spindle, frame, expected):
    for face in spindle.Faces:
        surf = face.Surface
        if not isinstance(surf, Part.Cylinder) or abs(surf.Radius - .6) > .001:
            continue
        delta = surf.Center - frame.origin
        if abs(delta.cross(frame.axis).Length - 7.5) < .001:
            angle = math.degrees(math.atan2(delta.dot(frame.v), delta.dot(frame.u)))
            near(math.remainder(angle - expected, 360), 0, .002, "installed handwheel angle")
            return angle
    raise ValueError("missing handwheel double-zero drilling")


def check_axis(solids, name, x, y, fractional):
    frame = Frame(name, x)
    position = x if name == "X" else y
    spindle = solid_with_extents(solids, frame.spindle_extents)
    carrier = solid_with_extents(solids, frame.carrier_extents)
    nut_target = (24 + position, 36 + position)
    land = relief_bounds(spindle, frame, (2.4, 2.3), frame.land)
    nut = relief_bounds(carrier, frame, (3.3, 3.3), nut_target)
    sample_lo, sample_hi = nut[0] + .015, nut[1] - .015
    report = {"nut_span_mm": nut, "engagement_mm": nut[1] - nut[0],
              "spindle_land_mm": land, "land_length_mm": land[1] - land[0],
              "handwheel_deg": rotation_marker(spindle, frame, -360 * position / PITCH),
              "sections": []}
    if not fractional:
        report["deep_checks"] = {"spindle": deep_check(spindle), "carrier": deep_check(carrier)}
    crosses = []
    for i, angle in enumerate(ANGULAR_STATIONS):
        # One complete land section also tests for missing turns outside the nut.
        whole_land = i == 0 and not fractional
        male_limits = (land[0] + .013, land[1] - .013) if whole_land else (nut[0] - 1, nut[1] + 1)
        male = Profile(spindle, frame, angle, *male_limits)
        female = Profile(carrier, frame, angle, nut[0] + .005, nut[1] - .005)
        male_stats, m = male.metrology(MALE_RADII, *male_limits)
        female_stats, f = female.metrology(FEMALE_RADII, sample_lo, sample_hi)
        crosses.append((m, f))
        mids = [sample_lo + (sample_hi - sample_lo) * j / 599 for j in range(600)]
        # Include every knot. Between successive knots both piecewise-linear
        # contours are linear and their separation has no interior minimum.
        axial = sorted(set(mids + [s for curve in (male, female) for s in curve.starts
                                  if sample_lo < s < sample_hi]))
        gap = [female.at(s) - male.at(s) for s in axial]
        near(min(gap), .070, .006, "minimum radial clearance")
        near(max(gap), .110, .006, "maximum radial clearance")
        mid_gap_index = min(range(len(axial)), key=gap.__getitem__)
        s = axial[mid_gap_index]
        p = frame.point(s, angle, .5 * (female.at(s) + male.at(s)))
        require(not spindle.isInside(p, 1e-6, False) and not carrier.isInside(p, 1e-6, False),
                f"{name} free-space witness inside material")
        report["sections"].append({"azimuth_deg": angle, "male": male_stats, "female": female_stats,
                                   "native_section_polyline_radial_gap_mm": [min(gap), max(gap)],
                                   "num_radial_comparisons": len(axial)})
        if fractional and i == 0:
            # Reversing the commanded angular sign adds 2*(360*travel/pitch)
            # to the screw angle. Compare at the same installed position.
            delta = math.remainder(720 * position / PITCH, 360)
            require(abs(delta) >= 60, "fractional pose cannot discriminate the rotary sign")
            def wrong_penetration(s):
                return male.at(s + delta * PITCH / 360) - female.at(s)
            s = max(mids, key=wrong_penetration)
            depth = wrong_penetration(s)
            require(depth > .1, "reversed screw sign produced no usable overlap witness")
            r = female.at(s) + depth * .5
            p = frame.point(s, angle, r)
            # Inverse-map the query into the actual imported spindle. A rigid
            # rotation preserves all distances to its boundary.
            spindle_point = frame.point(s, angle - delta, r)
            inside = [carrier.isInside(p, 1e-6, False), spindle.isInside(spindle_point, 1e-6, False)]
            require(all(inside), f"wrong-sign witness not immersed in both true solids: {inside}")
            boundary = [carrier.OuterShell.distToShape(Part.Vertex(p))[0],
                        spindle.OuterShell.distToShape(Part.Vertex(spindle_point))[0]]
            require(min(boundary) > .007, f"wrong-sign positive-volume witness too close to a face: {boundary}")
            report["wrong_sign"] = {"added_rotation_deg": delta, "axial_mm": s, "azimuth_deg": angle,
                                    "radius_mm": r, "installed_witness_xyz_mm": list(p),
                                    "boundary_distances_mm": boundary,
                                    "inscribed_common_ball_radius_mm": min(boundary) - .001}
    for index, gender in enumerate(("male", "female")):
        shifts = []
        for s in crosses[1][index][1:-1]:
            shifts.append(math.remainder(s - min(crosses[0][index], key=lambda a: abs(s-a)), PITCH))
        require(shifts, "insufficient circumference stations for hand check")
        for shift in shifts:
            near(shift, .25, .004, "right-hand advance per positive quarter turn")
        report[gender + "_quarter_turn_axial_advance_mm"] = statistics.median(shifts)
    minimum, witnesses, _ = spindle.distToShape(carrier)
    near(minimum, .035, .003, "3D nearest distance between the complete installed solids")
    report["minimum_spindle_to_carrier_distance_mm"] = minimum
    report["closest_points_xyz_mm"] = [list(p) for p in witnesses[0]]
    return report


def inspect_assembly(path, x, y, fractional):
    root = Part.read(str(path))
    solids = root.Solids
    require(len(solids) == 22 and all(s.isClosed() and s.isValid() for s in solids),
            f"{path.name}: expected 22 closed, valid solids")
    axes = {}
    for name in ("X", "Y"):
        print(f"{path.name} {name}-axis", flush=True)
        axes[name] = check_axis(solids, name, x, y, fractional)
    return {"file": path.name, "sha256": digest(path), "installed_solids": len(solids),
            "axis_positions_mm": [x, y], "axes": axes}


def deep_check(solid):
    require(solid.isClosed() and solid.Volume > 0, "open or empty solid")
    # FreeCAD raises on geometric/structural or BOP self-intersection errors.
    solid.check(True)
    return {"faces": len(solid.Faces), "volume_mm3": solid.Volume, "closed": True,
            "brep_and_bop_self_intersection_checks": "passed"}


def inspect_parts(directory):
    report = {}
    for name in ("x_spindle", "y_spindle", "carrier"):
        path = directory / (name + ".step")
        shape = Part.read(str(path))
        require(len(shape.Solids) == 1, f"{path}: expected one solid")
        report[name] = {"sha256": digest(path), **deep_check(shape.Solids[0])}
    return report


def export_fractional(executable, project, output, x, y):
    source = json.loads(project.read_text(encoding="utf-8"))
    source["parameters"].update(x_position=x, y_position=y)
    posed = output.with_suffix(".json")
    posed.write_text(json.dumps(source, indent=2) + "\n", encoding="utf-8")
    run = subprocess.run([str(executable), "export", str(posed), "xy_stage", str(output)],
                         capture_output=True, text=True, check=True)
    envelope = json.loads(run.stdout)
    require(envelope.get("ok"), f"CADex fractional export failed: {envelope}")
    return {"source_sha256": digest(project), "posed_source_sha256": digest(posed),
            "cadex_export": envelope["result"]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("home", type=Path)
    parser.add_argument("fractional", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--parts-directory", type=Path)
    parser.add_argument("--x", type=float, default=30.25)
    parser.add_argument("--y", type=float, default=19.375)
    parser.add_argument("--issue-from", type=Path, help="create the fractional STEP from this home project")
    parser.add_argument("--cadex", default="cadex")
    args = parser.parse_args()
    issue = (export_fractional(args.cadex, args.issue_from, args.fractional, args.x, args.y)
             if args.issue_from else None)
    report = {"freecad": App.Version()[:3], "occt": Part.OCC_VERSION, "units": "mm",
              "section_deflection_mm": SECTION_DEFLECTION,
              "home": inspect_assembly(args.home, 0, 0, False),
              "fractional": inspect_assembly(args.fractional, args.x, args.y, True)}
    if args.parts_directory:
        report["parts"] = inspect_parts(args.parts_directory)
    if issue:
        report["fractional_export"] = issue
    args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
