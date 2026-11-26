"""Audit CADex AP242 Part 21 parameter values against the MBx-IF Ed.2 EXPRESS file.

Install STEPutils 0.1 and extract the linked MBx-IF ZIP. Run
    python scripts/check-ap242-attributes.py ap242ed2_dis2_mim_lf_v1.101.exp mechanism.step audit.json

The audit covers data-section attribute mappings and value types for the CADex
exchange subset. A successful audit does not certify the complete EXPRESS model.
"""

import argparse
import hashlib
import json
import re
from collections import Counter
from dataclasses import dataclass
from functools import cache
from pathlib import Path

from steputils import p21

SCHEMA_URL = (
    "https://www.mbx-if.org/home/wp-content/uploads/2024/07/ap242ed2_mim_lf_v1.101.zip"
)
SCHEMA_SHA256 = "ff51beb1be6e78faebd52338da342fd1059da2840beaa7cfd08b4df8e7c5a410"
SCHEMA_ID = "AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF { 1 0 10303 442 3 1 4 }"


@dataclass(frozen=True)
class Attribute:
    owner: str
    name: str
    declared_type: str


class Schema:
    """Resolve inherited, redeclared and derived attributes in the Ed.2 longform."""

    def __init__(self, path):
        data = path.read_bytes()
        if hashlib.sha256(data).hexdigest() != SCHEMA_SHA256:
            raise ValueError(
                f"Expected the Ed.2 EXPRESS schema published at {SCHEMA_URL}"
            )
        source = re.sub(
            r"\(\*.*?\*\)|--[^\n]*", " ", data.decode("latin1"), flags=re.S
        ).lower()
        self.types = {
            name: " ".join(declaration.split())
            for name, declaration in re.findall(
                r"^type\s+(\w+)\s*=\s*([^;]+);", source, re.M
            )
        }
        self.parents = {}
        self.attributes = {}
        self.derived = {}
        self.redeclared = {}
        self.abstract = set()
        for name, body in re.findall(
            r"^entity\s+(\w+)\b(.*?)\bend_entity\s*;", source, re.M | re.S
        ):
            head, body = body.split(";", 1)
            if "abstract supertype" in " ".join(head.split()):
                self.abstract.add(name)
            parents = re.search(r"subtype\s+of\s*\(([^)]+)\)", head)
            self.parents[name] = (
                [base.strip() for base in parents[1].split(",")] if parents else []
            )
            blocks = re.split(r"^(derive|inverse|where|unique)\b", body, flags=re.M)
            attributes = []
            narrowed = {}
            for statement in blocks[0].split(";"):
                statement = " ".join(statement.split())
                if not statement:
                    continue
                field, declaration = map(str.strip, statement.split(":", 1))
                if field.startswith("self\\"):
                    owner, inherited = field[5:].split(".")
                    narrowed[owner, inherited] = declaration
                else:
                    attributes.append(Attribute(name, field, declaration))
            derived = set()
            for section, statements in zip(blocks[1::2], blocks[2::2]):
                if section == "derive":
                    derived.update(re.findall(r"self\\(\w+)\.(\w+)\s*:", statements))
            self.attributes[name] = attributes
            self.redeclared[name] = narrowed
            self.derived[name] = derived

    @cache
    def ancestry(self, name):
        """P21 internal mapping follows supertype order, visiting each common base once."""
        preceding = dict.fromkeys(
            base for parent in self.parents[name] for base in self.ancestry(parent)
        )
        return (*preceding, name)

    @cache
    def select_alternatives(self, declaration):
        names = declaration.split("(", 1)[1][:-1].split(",")
        return frozenset().union(*(self.select_members(name.strip()) for name in names))

    @cache
    def select_members(self, name):
        declaration = self.types.get(name)
        if declaration and declaration.startswith("select"):
            return self.select_alternatives(declaration)
        if declaration in self.types:
            return {name} | self.select_members(declaration)
        return {name}

    @cache
    def layout(self, components, simple):
        all_types = tuple(
            dict.fromkeys(base for name in components for base in self.ancestry(name))
        )
        if not simple and set(components) != set(all_types):
            raise ValueError(f"Missing partial type in external mapping {components}")
        if not simple and tuple(sorted(components, key=str.upper)) != components:
            raise ValueError(
                f"Wrong partial type order in external mapping {components}"
            )
        if simple and components[0] in self.abstract:
            raise ValueError(f"Abstract type {components[0]} used as a simple instance")
        derived = set().union(*(self.derived[t] for t in all_types))
        narrow = {}
        for t in all_types:
            narrow.update(self.redeclared[t])
        result = []
        for name in components:
            slots = []
            for base in self.ancestry(name) if simple else [name]:
                for attr in self.attributes[base]:
                    key = (attr.owner, attr.name)
                    slots.append(
                        (attr.name, narrow.get(key, attr.declared_type), key in derived)
                    )
            result.append(slots)
        return result


class Audit:
    def __init__(self, schema, document):
        self.schema = schema
        self.data = document
        self.attributes_checked = 0
        self.entity_counts = Counter()
        self.typed_values = Counter()
        self.errors = Counter()
        self.kinds = {}
        for instance in document:
            entities = self.parts(instance)
            # Looking up every name also rejects an unknown geometric or kinematic entity.
            self.kinds[instance.ref] = frozenset().union(
                *(schema.ancestry(e.name.lower()) for e in entities)
            )

    @staticmethod
    def parts(instance):
        return (
            [instance.entity]
            if p21.is_simple_entity_instance(instance)
            else instance.entities
        )

    def valid_value(self, value, declaration):
        if declaration in self.schema.parents:
            return p21.is_reference(value) and declaration in self.kinds.get(value, ())
        if declaration in self.schema.types:
            return self.valid_value(value, self.schema.types[declaration])
        if declaration.startswith("select"):
            allowed = self.schema.select_alternatives(declaration)
            if p21.is_reference(value):
                return not self.kinds.get(value, frozenset()).isdisjoint(allowed)
            if p21.is_typed_parameter(value):
                name = value.type_name.lower()
                self.typed_values[name] += 1
                return name in allowed and self.valid_value(value.param, name)
            return False
        if declaration.startswith("enumeration"):
            members = [t.strip() for t in declaration.split("(", 1)[1][:-1].split(",")]
            return p21.is_enum(value) and value.lower().strip(".") in members
        if declaration == "boolean":
            return p21.is_enum(value) and value in (".T.", ".F.")
        if declaration == "logical":
            return p21.is_enum(value) and value in (".T.", ".F.", ".U.")
        if declaration.startswith("string"):
            return p21.is_string(value)
        if declaration == "integer":
            return p21.is_integer(value)
        if declaration == "real":
            return p21.is_real(value)
        if declaration == "number":
            return p21.is_integer(value) or p21.is_real(value)
        aggregate = re.fullmatch(
            r"(set|bag|array|list)\s*(?:\[\s*(\d+)\s*:\s*(\d+|\?)\s*\])?\s*of\s*(unique\s+)?(.+)",
            declaration,
        )
        if not aggregate:
            raise ValueError(f"Unhandled value declaration {declaration}")
        kind, low, high, unique, element = aggregate.groups()
        if not isinstance(value, (tuple, list)):
            return False
        if kind == "array" and len(value) != int(high) - int(low) + 1:
            return False
        if kind != "array" and (
            low
            and len(value) < int(low)
            or high not in ("?", None)
            and len(value) > int(high)
        ):
            return False
        if (kind == "set" or unique) and len(set(map(str, value))) != len(value):
            return False
        return all(self.valid_value(v, element) for v in value)

    def inspect(self, instance):
        entities = self.parts(instance)
        names = tuple(e.name.lower() for e in entities)
        slots_by_entity = self.schema.layout(
            names, p21.is_simple_entity_instance(instance)
        )
        for entity, fields in zip(entities, slots_by_entity):
            self.entity_counts[entity.name] += 1
            if len(entity.params) != len(fields):
                self.errors[
                    f"{entity.name}: {len(entity.params)} arguments, expected {len(fields)}"
                ] += 1
                continue
            for (field, declaration, derived), value in zip(fields, entity.params):
                self.attributes_checked += 1
                if derived:
                    valid = p21.is_unset_parameter(value) and value == "*"
                elif p21.is_unset_parameter(value):
                    valid = value == "$" and declaration.startswith("optional ")
                else:
                    valid = self.valid_value(
                        value, declaration.removeprefix("optional ")
                    )
                if not valid:
                    expected = "derived (*)" if derived else declaration
                    self.errors[
                        f"{instance.ref} {entity.name}.{field}: expected {expected}, got {str(value)[:70]}"
                    ] += 1


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("schema", type=Path)
    parser.add_argument("step", type=Path)
    parser.add_argument("report", type=Path)
    args = parser.parse_args()
    model = p21.readfile(str(args.step))
    header = model.header["FILE_SCHEMA"].params[0]
    audit = Audit(Schema(args.schema), model)
    if list(header) != [SCHEMA_ID]:
        audit.errors["FILE_SCHEMA is not the AP242 Edition 2 identifier"] += 1
    for instance in model:
        audit.inspect(instance)
    errors = sum(audit.errors.values())
    result = {
        "input": args.step.name,
        "sha256": hashlib.sha256(args.step.read_bytes()).hexdigest(),
        "express_source": SCHEMA_URL,
        "express_sha256": SCHEMA_SHA256,
        "parser": "STEPutils 0.1",
        "scope": "P21 internal/external attribute counts, inherited declarations, mandatory/optional/derived slots, references and SELECT target types, primitives, aggregate bounds, enum members and Ed.2 header. Global rules, arbitrary WHERE functions, inverse cardinality and complex subtype constraints are outside this audit.",
        "instances": len(model),
        "attributes_checked": audit.attributes_checked,
        "entity_types": dict(sorted(audit.entity_counts.items())),
        "typed_value_types": dict(sorted(audit.typed_values.items())),
        "errors": dict(audit.errors.most_common(40)),
        "error_count": errors,
    }
    args.report.write_text(json.dumps(result, indent=2) + "\n", encoding="utf8")
    print(
        f"{len(model)} instances, {audit.attributes_checked} attribute slots, {errors} errors"
    )
    return int(errors > 0)


if __name__ == "__main__":
    raise SystemExit(main())
