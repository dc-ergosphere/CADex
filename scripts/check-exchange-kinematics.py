"""Check a threaded X60 AP242 mechanism using steputils and NumPy.

Follow product usages and shape associations to resolve the installed physical
parts. At each commanded X/Y position, independently build their expected
transforms and check every encoded joint and screw-closure equation.

python check-exchange-kinematics.py A/mechanism.step report.json --x-home 30 --y-home 20
Add --occt to record a third-party translator's entity-level diagnostics.
"""
import argparse
import hashlib
import json
import math
import re
import tempfile
from collections import defaultdict
from dataclasses import dataclass
from importlib.metadata import packages_distributions, version
from pathlib import Path

import numpy as np
from steputils import p21


def require(condition, message):
    if not condition:
        raise ValueError(message)


def near(value, expected, label):
    if not np.allclose(value, expected, rtol=0, atol=1e-7):
        raise ValueError(f"{label}: measured {np.asarray(value)}, expected {expected}")


def single(records, label):
    require(len(records) == 1, f"Expected one {label}, found {len(records)}")
    return next(iter(records))


def translation(vector):
    out = np.eye(4)
    out[:3, 3] = vector
    return out


def rotation(axis, angle):
    x, y, z = axis
    k = np.array([[0., -z, y], [z, 0., -x], [-y, x, 0.]])
    out = np.eye(4)
    out[:3, :3] += math.sin(angle) * k + (1 - math.cos(angle)) * (k @ k)
    return out


Z = np.array([0., 0., 1.])
SCREW = "SCREW_PAIR"
TURN = "REVOLUTE_PAIR_WITH_RANGE"
SLIDE = "LOW_ORDER_KINEMATIC_PAIR_WITH_RANGE"
FIXED = "FULLY_CONSTRAINED_PAIR"


class File:
    """Index typed STEP attributes from an independent ISO 10303-21 parser."""

    def __init__(self, path):
        data = p21.readfile(str(path))
        self.by_type = defaultdict(dict)
        for section in data.data:
            for instance in section.instances.values():
                entities = [instance.entity] if isinstance(instance, p21.SimpleEntityInstance) else instance.entities
                for entity in entities:
                    self.by_type[entity.name][instance.ref] = entity.params

    def all(self, typ):
        return self.by_type[typ]

    def frame(self, ref):
        _, origin, z, x = self.all("AXIS2_PLACEMENT_3D")[ref]
        c = self.all("CARTESIAN_POINT")[origin][1]
        z = np.array(self.all("DIRECTION")[z][1])
        x = np.array(self.all("DIRECTION")[x][1])
        z = z / np.linalg.norm(z)
        x = x - np.dot(x, z) * z
        x = x / np.linalg.norm(x)
        out = translation(c)
        out[:3, :3] = np.column_stack((x, np.cross(z, x), z))
        return out

    def transform(self, ref):
        _, _, f1, f2 = self.all("ITEM_DEFINED_TRANSFORMATION")[ref]
        return self.frame(f2) @ np.linalg.inv(self.frame(f1))

    def check_units(self, context):
        unit_ids, = self.all("GLOBAL_UNIT_ASSIGNED_CONTEXT")[context]
        units = [self.all("SI_UNIT").get(ref) for ref in unit_ids]
        require((".MILLI.", ".METRE.") in units and ("$", ".RADIAN.") in units,
                f"Expected millimetres and radians in context {context}")


def products(f):
    """Find each installed path from the product tree and physical placements."""
    pds = f.all("PRODUCT_DEFINITION_SHAPE")
    usage = f.all("NEXT_ASSEMBLY_USAGE_OCCURRENCE")
    rr = f.all("REPRESENTATION_RELATIONSHIP")
    rrwt = f.all("REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION")
    definitions = {pds[shape][2]: rep for shape, rep in f.all("SHAPE_DEFINITION_REPRESENTATION").values()}
    children = defaultdict(list)
    locals_by_usage = {}
    for relation, associated in f.all("CONTEXT_DEPENDENT_SHAPE_REPRESENTATION").values():
        ref = pds[associated][2]
        if ref not in usage:
            continue
        _, name, _, parent, child, _ = usage[ref]
        _, _, first, second = rr[relation]
        m = f.transform(rrwt[relation][0])
        if (first, second) == (definitions[parent], definitions[child]):
            m = np.linalg.inv(m)
        else:
            require((first, second) == (definitions[child], definitions[parent]), f"Unrelated product transformation {ref}")
        children[parent].append((name, child, ref))
        locals_by_usage[ref] = m
    root = single(set(children) - {row[4] for row in usage.values()}, "top-level product definition")
    occurrences = {}
    def visit(parent, prefix, world, chain):
        for name, child, ref in children[parent]:
            path = f"{prefix}/{name}" if prefix else str(name)
            placed = world @ locals_by_usage[ref]
            ids = chain + (ref,)
            if child in children:
                visit(child, path, placed, ids)
            else:
                require(ids not in occurrences, f"Duplicate physical usage {path}")
                occurrences[ids] = (path, definitions[child], placed)
    visit(root, "", np.eye(4), ())

    def usage_chain(ref):
        if ref in usage:
            return (ref,)
        record = f.all("SPECIFIED_HIGHER_USAGE_OCCURRENCE")[ref]
        upper, tail = record[-2:]
        last = usage_chain(upper)
        require(usage[last[-1]][4] == usage[tail][3], f"Discontinuous assembly usage {ref}")
        require(record[3:5] == (root, usage[tail][4]), f"Incorrect product definitions in higher usage {ref}")
        return last + (tail,)
    return root, occurrences, usage_chain


def link_geometry(f):
    root, occurrences, usage_chain = products(f)
    links = {}
    associations = f.all("KINEMATIC_LINK_REPRESENTATION_ASSOCIATION")
    rr = f.all("REPRESENTATION_RELATIONSHIP")
    for association, product_relation in f.all("CONTEXT_DEPENDENT_KINEMATIC_LINK_REPRESENTATION").values():
        usage = f.all("PRODUCT_DEFINITION_RELATIONSHIP_KINEMATICS")[product_relation][2]
        path, shape, world = occurrences[usage_chain(usage)]
        fields = associations[association] or rr[association]
        require(fields[3] == shape, f"{path} associated with the wrong solid representation")
        if association in f.all("REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION"):
            transform, = f.all("REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION")[association]
            world = world @ f.transform(transform)
        link_rep = fields[2]
        f.check_units(f.all("RIGID_LINK_REPRESENTATION")[link_rep][2])
        require(shape in f.all("ADVANCED_BREP_SHAPE_REPRESENTATION"), f"{path} missing its B-rep representation")
        require(link_rep not in links, f"Multiple shape occurrences assigned to kinematic link {link_rep}")
        links[link_rep] = (path, world)
    require(len(links) == len(occurrences) == 22, "Not all 22 installed solids have physical link representations")
    require(len({p for p, _ in links.values()}) == 22, "Duplicate part occurrence among link representations")
    return root, links


def kinematic_group(path):
    if path == "spindle":
        return "x screw"
    if path == "slide/upper/spindle":
        return "y screw"
    if path == "slide/upper/slide":
        return "y carriage"
    if path.startswith("slide/"):
        return "crosshead"
    return "base"


@dataclass
class Pair:
    ref: str
    kind: str
    parents: tuple
    groups: tuple
    matrix1: np.ndarray
    matrix2: np.ndarray
    home: float
    pitch: float | None
    range: list | None
    axis: str | None


def read_graph(f, xhome, yhome):
    root, links = link_geometry(f)
    rid, mechanism = single(f.all("MECHANISM_REPRESENTATION").items(), "mechanism representation")
    f.check_units(mechanism[2])
    state = single(f.all("MECHANISM_STATE_REPRESENTATION").values(), "mechanism state")
    require(state[3] == rid, "State refers to a different mechanism")
    prop, related, base = single(f.all("KINEMATIC_PROPERTY_MECHANISM_REPRESENTATION").values(), "mechanism property")
    require(related == rid and f.all("PRODUCT_DEFINITION_KINEMATICS")[prop][2] == root, "Mechanism attached to wrong assembly")
    require(kinematic_group(links[base][0]) == "base", "Wrong mechanism ground")
    topology = f.all("KINEMATIC_TOPOLOGY_STRUCTURE")[mechanism[3]][1]
    seen_joints = set()
    seen_states = set()
    pairs = []
    type_by_kind = {SLIDE: "LOW_ORDER_KINEMATIC_PAIR_VALUE", TURN: "REVOLUTE_PAIR_VALUE", SCREW: "SCREW_PAIR_VALUE"}
    fixed_edges = defaultdict(set)
    expected = {
        (SLIDE, "base", "crosshead"): "X", (TURN, "base", "x screw"): "X", (SCREW, "x screw", "crosshead"): "X",
        (SLIDE, "crosshead", "y carriage"): "Y", (TURN, "crosshead", "y screw"): "Y", (SCREW, "y screw", "y carriage"): "Y",
    }
    for relation in mechanism[1]:
        _, _, _, first, second, operation = f.all("PAIR_REPRESENTATION_RELATIONSHIP")[relation]
        reps = f.all("RIGID_LINK_REPRESENTATION")
        kind = single([k for k in (*type_by_kind, FIXED) if operation in f.all(k)], "pair type")
        spec = f.all(kind)[operation]
        if kind == TURN:
            # External mapping of an actuated revolute pair uses the inherited
            # attribute lists of the separate EXPRESS partial entity types.
            actual = f.all("ACTUATED_KINEMATIC_PAIR").get(operation)
            require(actual == ("$", "$", "$", "$", "$", ".BIDIRECTIONAL."),
                    f"Spindle {operation} is missing bidirectional rotary actuation")
            require(operation in f.all("REVOLUTE_PAIR") and len(spec) == 2, "Incomplete revolute complex record")
            frame1, frame2 = f.all("ITEM_DEFINED_TRANSFORMATION")[operation][2:4]
            joint, = f.all("KINEMATIC_PAIR")[operation]
        else:
            frame1, frame2, joint = spec[3:6]
        require(joint in topology and joint not in seen_joints, "Duplicate or disconnected joint")
        seen_joints.add(joint)
        require(frame1 in reps[first][1] and frame2 in reps[second][1], "Pair frames outside their physical links")
        require(f.all("KINEMATIC_JOINT")[joint][1:3] == (reps[first][3], reps[second][3]), "Topology endpoints inconsistent with pair")
        p1, w1 = links[first]
        p2, w2 = links[second]
        groups = (kinematic_group(p1), kinematic_group(p2))
        home, pitch, bounds, axis = 0, None, None, None
        if kind == FIXED:
            require(groups[0] == groups[1], f"Rigid mate spans independently moving parts {p1}, {p2}")
            fixed_edges[p1].add(p2)
            fixed_edges[p2].add(p1)
        else:
            axis = expected.pop((kind, *groups), None)
            require(axis, f"Unexpected or duplicate {kind} between {p1} and {p2}")
            valueid, value = single([(ref, v) for ref, v in f.all(type_by_kind[kind]).items() if v[1] == operation], "joint value")
            seen_states.add(valueid)
            pos, stroke = (xhome, 60.) if axis == "X" else (yhome, 40.)
            if kind == SLIDE:
                require(list(spec[6:12]) == [".F.", ".F.", ".T.", ".F.", ".F.", ".F."], f"{axis} slider DOFs")
                home = value[4]
                near(value[2:], [0, 0, pos, 0, 0, 0], f"{axis} slider home")
                bounds = list(spec[-2:])
                near(bounds, [0, stroke], f"{axis} slider range")
            elif kind == TURN:
                home = value[2]
                near(home, -math.tau * pos, f"{axis} spindle home (rad)")
                bounds = list(spec[-2:])
                near(bounds, [-math.tau * stroke, 0.], f"{axis} spindle range")
            else:
                home = value[2]
                pitch = spec[6]
                require(math.isfinite(pitch) and pitch != 0., "Missing screw pitch")
        pairs.append(Pair(operation, kind, (p1, p2), groups, w1 @ f.frame(frame1), w2 @ f.frame(frame2), home, pitch, bounds, axis))
    require(not expected, f"Missing pairs {list(expected)}")
    require(seen_states == set(state[1]) and seen_joints == set(topology), "Incomplete state or topology membership")
    require(set(f.all("ACTUATED_KINEMATIC_PAIR")) == {p.ref for p in pairs if p.kind == TURN},
            "Unexpected extra actuated coordinate in X60")
    by_group = defaultdict(set)
    by_path = {}
    for path, world in links.values():
        by_path[path] = world
        by_group[kinematic_group(path)].add(path)
    for group, members in by_group.items():
        seen = set()
        pending = [next(iter(members))]
        while pending:
            path = pending.pop()
            if path not in seen:
                seen.add(path)
                pending.extend(fixed_edges[path])
        require(seen == members, f"Incomplete physical rigid group {group}")
    near(by_path["slide/block"][:3, 3], [30 + xhome, 0, 0], "Crosshead geometry at stated position")
    near(by_path["slide/upper/bed"][:3, 3], [30 + xhome, -50, 34], "Y bed geometry at stated position")
    near(by_path["slide/upper/slide"][:3, 3], [30 + xhome, yhome - 20, 34], "Y carriage geometry at stated position")
    return pairs, by_group


def simulate(pairs, x, y, xhome, yhome):
    dx, dy = x - xhome, y - yhome
    tx, ty = translation([dx, 0, 0]), translation([0, dy, 0])
    x_pivot = translation([0, 0, 21])
    y_pivot = translation([30 + xhome, -50, 55])
    moves = {
        "base": np.eye(4),
        "x screw": x_pivot @ rotation([1, 0, 0], -math.tau * dx) @ np.linalg.inv(x_pivot),
        "crosshead": tx,
        "y screw": tx @ y_pivot @ rotation([0, 1, 0], -math.tau * dy) @ np.linalg.inv(y_pivot),
        "y carriage": tx @ ty,
    }
    for p in pairs:
        a, b = p.groups
        measured = np.linalg.inv(moves[a] @ p.matrix1) @ (moves[b] @ p.matrix2)
        target = np.eye(4)
        if p.kind == SLIDE:
            target = translation([0, 0, x if p.axis == "X" else y])
        elif p.kind == TURN:
            target = rotation(Z, -math.tau * (x if p.axis == "X" else y))
        elif p.kind == SCREW:
            # For a positive slide increment the nut sees a positive rotation
            # relative to the spindle. ISO 10303-105 defines translation as
            # pitch times that relative angle in radians divided by 2 pi.
            angle = p.home + math.tau * (dx if p.axis == "X" else dy)
            target = translation([0, 0, p.pitch * angle / math.tau]) @ rotation(Z, angle)
        near(measured, target, f"{p.kind} {p.parents} at ({x}, {y})")


def check(path, xhome, yhome):
    pairs, groups = read_graph(File(path), xhome, yhome)
    cases = [(xhome, yhome), (xhome + 1, yhome), (xhome - 1, yhome), (xhome, yhome + 1), (xhome, yhome - 1),
             (xhome + .25, yhome - .375), (0, 0), (60, 0), (0, 40), (60, 40)]
    for x, y in cases:
        simulate(pairs, x, y, xhome, yhome)
    trace = [{"operator": p.ref, "type": p.kind, "link_occurrences": p.parents, "axis": p.axis, "home": p.home,
              "actuation": "bidirectional rotation about local +Z" if p.kind == TURN else None,
              "range": p.range, "pitch_mm_per_relative_turn": p.pitch} for p in pairs if p.axis]
    return {"rigid_groups": {k: sorted(paths) for k, paths in groups.items()}, "pair_trace": trace,
            "tested_absolute_xy_mm": cases, "pair_count": len(pairs)}


def mutate(source, ref, value):
    pattern = rf"(?m)(^\s*{re.escape(ref)}\s*=\s*[A-Z_]+\([^;]*,)[^,()]+(\);)"
    changed, n = re.subn(pattern, lambda m: f"{m[1]}{value}{m[2]}", source)
    require(n == 1, f"Could not substitute STEP argument in {ref}")
    return changed


def occt_diagnostics(path):
    from OCP.IFSelect import IFSelect_ReturnStatus
    from OCP.STEPControl import STEPControl_Reader

    reader = STEPControl_Reader()
    status = reader.ReadFile(str(path))
    require(status == IFSelect_ReturnStatus.IFSelect_RetDone, f"OCCT file load failed with {status}")
    model = reader.StepModel()
    issues = defaultdict(list)
    for i in range(1, model.NbEntities() + 1):
        if not model.IsErrorEntity(i) and not model.IsUnknownEntity(i):
            continue
        obj = model.Value(i)
        messages = []
        if model.IsReportEntity(i):
            check = model.ReportEntity(i).Check()
            messages = [check.CFail(j) for j in range(1, 1 + check.NbFails())]
        issues[(obj.DynamicType().Name(), tuple(messages))].append(model.IdentLabel(obj))
    distribution = single(packages_distributions()["OCP"], "installed OCP distribution")
    return {"ocp_distribution": distribution, "version": version(distribution), "result": str(status), "entities": model.NbEntities(),
            "errored_or_unrecognised": sum(map(len, issues.values())),
            "diagnostics": [{"type": ty, "messages": messages, "entity_labels": nums}
                            for (ty, messages), nums in issues.items()]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("step", type=Path)
    parser.add_argument("report", type=Path)
    parser.add_argument("--x-home", type=float, default=30)
    parser.add_argument("--y-home", type=float, default=20)
    parser.add_argument("--occt", action="store_true")
    args = parser.parse_args()
    report = check(args.step, args.x_home, args.y_home)
    source = args.step.read_text(encoding="ascii")
    controls = []
    with tempfile.TemporaryDirectory() as work:
        for kind, axis, change, expected in [(SCREW, "X", "reverse screw hand", "SCREW_PAIR"),
                                              (SLIDE, "Y", "extend Y travel by 1 mm", "Y slider range")]:
            row = single([p for p in report["pair_trace"] if p["axis"] == axis and p["type"] == kind], change)
            value = -row["pitch_mm_per_relative_turn"] if kind == SCREW else row["range"][1] + 1
            candidate = Path(work) / "control.step"
            candidate.write_text(mutate(source, row["operator"], f"{value:.12E}"), encoding="ascii")
            try:
                check(candidate, args.x_home, args.y_home)
            except ValueError as e:
                require(expected in str(e), f"Negative control rejected for an unrelated reason: {e}")
                controls.append({"change": change, "operator": row["operator"], "rejected": True, "diagnostic": str(e).splitlines()[0]})
            else:
                raise AssertionError(f"Negative control accepted: {change}")
    report.update(source_sha256=hashlib.sha256(args.step.read_bytes()).hexdigest(), steputils=version("steputils"),
                  numpy=version("numpy"), accepted=True, negative_controls=controls)
    if args.occt:
        report["occt_reader"] = occt_diagnostics(args.step)
    args.report.parent.mkdir(parents=True, exist_ok=True)
    args.report.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(f"Accepted {report['pair_count']} physical pairs at {len(report['tested_absolute_xy_mm'])} poses; rejected both controls")


if __name__ == "__main__":
    main()
