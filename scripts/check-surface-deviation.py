"""Check a bidirectional CADex surface report against two STEP files using FreeCAD.

Run with FreeCAD's Python. STEP coordinates must use the report's part or
assembly frame. The optional acceptance limit applies only to points sampled.
"""
import argparse
import hashlib
import json
import math
from pathlib import Path

import FreeCAD
import Part


def read_boundary(path):
    solids = Part.read(str(path)).Solids
    if len(solids) != 1:
        raise ValueError(f"Expected one solid in {path}, found {len(solids)}")
    solid = solids[0]
    solid.check(True)
    if not solid.isValid() or not solid.isClosed():
        raise ValueError(f"Invalid or open solid in {path}")
    return solid, Part.makeCompound(solid.Faces)


def sample_points(shape):
    for vertex in shape.Vertexes:
        yield "vertices", vertex.Point
    for edge in shape.Edges:
        if edge.Degenerated:
            continue
        lo, hi = edge.FirstParameter, edge.LastParameter
        for ratio in (0.173, 0.461, 0.827):
            yield "edges", edge.valueAt(lo + ratio * (hi - lo))
    for face in shape.Faces:
        u0, u1, v0, v1 = face.ParameterRange
        for i in range(5):
            for j in range(5):
                u = u0 + (u1 - u0) * (i + 0.37) / 5
                v = v0 + (v1 - v0) * (j + 0.63) / 5
                if face.isPartOfDomain(u, v):
                    yield "face_interiors", face.valueAt(u, v)


def distance(point, boundary):
    value = Part.Vertex(point).distToShape(boundary)[0]
    if not math.isfinite(value):
        raise ValueError("Nonfinite boundary distance")
    return value


def check_direction(source, target, direction, tolerance):
    shape, source_faces = source
    _, target_faces = target
    witness = direction["worst_sample"]
    p = FreeCAD.Vector(*witness["source_mm"])
    q = FreeCAD.Vector(*witness["target_mm"])
    native = direction["maximum_observed_mm"]
    values = {"source_on_step_mm": distance(p, source_faces),
              "destination_on_step_mm": distance(q, target_faces),
              "distance_in_step_mm": distance(p, target_faces),
              "witness_pair_length_mm": (p - q).Length}
    errors = [values["source_on_step_mm"], values["destination_on_step_mm"],
              abs(values["distance_in_step_mm"] - native),
              abs(values["witness_pair_length_mm"] - native)]
    if max(errors) > tolerance:
        raise ValueError(f"STEP witness discrepancy exceeds {tolerance} mm: {values}, CADex {native}")
    counts = {"vertices": 0, "edges": 0, "face_interiors": 0}
    maximum = -1.0
    worst = None
    for kind, point in sample_points(shape):
        counts[kind] += 1
        value = distance(point, target_faces)
        if value > maximum:
            maximum, worst = value, {"kind": kind, "source_mm": list(point)}
    return {"source_faces": len(shape.Faces), "native_maximum_observed_mm": native,
            "native_witness_readback": values, "independent_samples": counts,
            "independent_maximum_observed_mm": maximum, "independent_worst": worst}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("before_step", "after_step", "report", "result"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--witness-agreement-mm", type=float, default=1e-5)
    parser.add_argument("--max-sampled-mm", type=float)
    args = parser.parse_args()
    for limit in (args.witness_agreement_mm, args.max_sampled_mm):
        if limit is not None and (not math.isfinite(limit) or limit < 0):
            parser.error("Distance limits must be finite and nonnegative")
    payload = json.loads(args.report.read_bytes())
    record = payload.get("result", payload)
    if record["format"] != "cadex-surface-deviation/1" or record["sampling"]["global_upper_bound"]:
        raise ValueError("Expected a sampled bidirectional surface deviation report")
    before, after = read_boundary(args.before_step), read_boundary(args.after_step)
    result = {"reader": "FreeCAD " + ".".join(FreeCAD.Version()[:3]), "occt": Part.OCC_VERSION,
              "witness_agreement_mm": args.witness_agreement_mm,
              "sample_acceptance_mm": args.max_sampled_mm, "global_upper_bound": False,
              "input_sha256": {name: hashlib.sha256(getattr(args, name).read_bytes()).hexdigest()
                               for name in ("before_step", "after_step", "report")}}
    for key, source, target in [("before_to_after", before, after), ("after_to_before", after, before)]:
        data = check_direction(source, target, record[key], args.witness_agreement_mm)
        if args.max_sampled_mm is not None and max(data["independent_maximum_observed_mm"],
                                                  data["native_maximum_observed_mm"]) > args.max_sampled_mm:
            raise ValueError(f"Observed boundary distance exceeds the requested sample limit: {key} {data}")
        result[key] = data
    args.result.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
