#!/usr/bin/env python3
"""validate_yaml.py — YAML 1.2 validation gate for XIFT protocol artifacts.

XIFT makes YAML 1.2-compliant parsing a normative requirement for protocol
artifacts (conformance-case registry, OpenAPI contract): under YAML 1.1 the
"Norway problem" (unquoted ``no``/``on``/``off``/octals/sexagesimals) silently
corrupts opaque IDs and enum values. This gate validates the repository's
protocol YAML with YAML 1.2 core-schema semantics and structural checks.

Checks (tag in brackets; H = hard, A = advisory):

  y1 [H] file parses as YAML
  y2 [H] duplicate mapping keys rejected (mirrors the JCS duplicate-key rule)
  y3 [H/A] YAML 1.1/1.2 divergent plain scalars (Norway problem): HARD under
           tests/compliance/ (opaque IDs), advisory elsewhere
  o1 [H] OpenAPI sanity (documents with a top-level ``openapi`` key): info
         present, non-empty paths, every operation has responses, unique
         operationIds, ``$ref`` targets resolve (internal pointers and
         relative files)
  c1 [H] conformance registry shape (tests/compliance/conformance.yaml):
         ``cases`` list of closed rows {id, title, normative_source, status,
         harness?}; semantic case-ID grammar; unique IDs; empty file is an
         advisory SKIP (population pending)
  b1 [H] public-boundary tokens: no private-repo paths in public YAML

Implementation note: PyYAML is a YAML 1.1 parser; this tool strips the 1.1
implicit resolvers (bool/int/float/timestamp/value) and installs YAML 1.2
core-schema resolvers, so scalars resolve with 1.2 semantics. The y3 lint
additionally flags plain scalars whose meaning would differ under a 1.1
parser, because external consumers may not apply this discipline.

CLI:

  validate_yaml.py [--root PATH] [--report] [FILES ...]

Default file set (relative to --root, which defaults to the repo root
inferred from this script's location): contracts/**/*.yaml|yml and
tests/**/*.yaml|yml. Exit code = number of hard violations (0 = clean);
exit 2 on environment/usage errors.
"""

from __future__ import annotations

import argparse
import glob as globmod
import os
import re
import sys

try:
    import yaml
except ModuleNotFoundError:  # pragma: no cover
    sys.stderr.write(
        "validate_yaml.py: PyYAML is required (python3-yaml); not found.\n"
    )
    sys.exit(2)

# --------------------------------------------------------------------------- #
# YAML 1.2 core-schema loader on top of PyYAML (a YAML 1.1 parser).            #
# --------------------------------------------------------------------------- #

_STRIPPED_TAGS = {
    "tag:yaml.org,2002:bool",
    "tag:yaml.org,2002:int",
    "tag:yaml.org,2002:float",
    "tag:yaml.org,2002:timestamp",
    "tag:yaml.org,2002:value",
}


class DuplicateKeyError(yaml.YAMLError):
    pass


class Y12Loader(yaml.SafeLoader):
    """SafeLoader with YAML 1.2 core-schema implicit resolvers and
    duplicate-key rejection."""


# Strip the YAML 1.1 implicit resolvers for the divergent types.
Y12Loader.yaml_implicit_resolvers = {
    ch: [(tag, rx) for tag, rx in resolvers if tag not in _STRIPPED_TAGS]
    for ch, resolvers in yaml.SafeLoader.yaml_implicit_resolvers.items()
}

# YAML 1.2 core-schema resolvers (JSON-compatible plus 0o/0x ints).
Y12Loader.add_implicit_resolver(
    "tag:yaml.org,2002:bool",
    re.compile(r"^(?:true|True|TRUE|false|False|FALSE)$"),
    list("tTfF"),
)
Y12Loader.add_implicit_resolver(
    "tag:yaml.org,2002:int",
    re.compile(r"^(?:[-+]?[0-9]+|0o[0-7]+|0x[0-9a-fA-F]+)$"),
    list("-+0123456789"),
)
Y12Loader.add_implicit_resolver(
    "tag:yaml.org,2002:float",
    re.compile(
        r"^(?:[-+]?(?:\.[0-9]+|[0-9]+(?:\.[0-9]*)?)(?:[eE][-+]?[0-9]+)?"
        r"|[-+]?\.(?:inf|Inf|INF)|\.(?:nan|NaN|NAN))$"
    ),
    list("-+0123456789."),
)


def _construct_mapping(loader: Y12Loader, node, deep=False):
    seen = set()
    for key_node, _value_node in node.value:
        key = loader.construct_object(key_node, deep=True)
        try:
            hashable = key if not isinstance(key, list) else tuple(key)
        except TypeError:
            hashable = repr(key)
        if hashable in seen:
            raise DuplicateKeyError(
                "duplicate mapping key %r at line %d"
                % (key, key_node.start_mark.line + 1)
            )
        seen.add(hashable)
    return yaml.SafeLoader.construct_mapping(loader, node, deep)


Y12Loader.add_constructor("tag:yaml.org,2002:map", _construct_mapping)

# Plain scalars whose resolution differs between YAML 1.1 and 1.2 core.
_AMBIGUOUS_11 = re.compile(
    r"^(?:y|Y|yes|Yes|YES|n|N|no|No|NO|on|On|ON|off|Off|OFF"  # 1.1 booleans
    r"|[-+]?0[0-7]+"                                          # 1.1 octal
    r"|[-+]?[0-9][0-9_]*(?::[0-5]?[0-9])+(?:\.[0-9_]*)?"      # sexagesimal
    r"|[0-9_]+_[0-9_]*)$"                                     # 1.1 '_' digits
)

# Tokens never valid in a public protocol artifact (private-repo paths;
# ADR citations *by ID* remain legitimate and are not matched).
_BOUNDARY = re.compile(
    r"xift-internal|flow-assets/|research/sources/|steering/xift-"
)

_CASE_ID = re.compile(
    r"^(?:CORE|C[1-7]|CX|CUS|IOP)\.[0-9]{2}$"
    r"|^(?:GOV|PRO|ENC|REV|QLT|ONT|BUNDLE)-[0-9]{2}$"
)
_CASE_STATUS = {"planned", "implemented"}
_CASE_REQUIRED = {"id", "title", "normative_source", "status"}
_CASE_ALLOWED = _CASE_REQUIRED | {"harness"}

_HTTP_METHODS = {
    "get", "put", "post", "delete", "options", "head", "patch", "trace",
}


# --------------------------------------------------------------------------- #
# Findings.                                                                    #
# --------------------------------------------------------------------------- #

class Report:
    def __init__(self) -> None:
        self.hard: list[str] = []
        self.advisory: list[str] = []
        self.counts: dict[str, list[int]] = {}

    def add(self, check: str, hard: bool, where: str, msg: str) -> None:
        line = "%s %s: [%s] %s" % ("HARD" if hard else "warn", where, check, msg)
        (self.hard if hard else self.advisory).append(line)
        self.counts.setdefault(check, [0, 0])[0 if hard else 1] += 1


# --------------------------------------------------------------------------- #
# Per-file checks.                                                             #
# --------------------------------------------------------------------------- #

def _walk_nodes(node):
    yield node
    if isinstance(node, yaml.CollectionNode):
        for child in node.value:
            pair = child if isinstance(child, tuple) else (child,)
            for sub in pair:
                yield from _walk_nodes(sub)


def check_yaml_level(path: str, rel: str, text: str, rep: Report) -> object:
    """y1/y2/y3/b1. Returns the parsed document (or None)."""
    strict_ambiguity = rel.replace(os.sep, "/").startswith("tests/compliance/")

    # b1 — boundary tokens on the raw text (line-accurate).
    for i, raw in enumerate(text.splitlines(), 1):
        if _BOUNDARY.search(raw):
            rep.add("b1", True, "%s:%d" % (rel, i),
                    "private-repo path token in public YAML")

    # y1/y2 — parse with 1.2 semantics and duplicate-key rejection.
    try:
        docs = list(yaml.load_all(text, Loader=Y12Loader))
    except DuplicateKeyError as exc:
        rep.add("y2", True, rel, str(exc))
        return None
    except yaml.YAMLError as exc:
        rep.add("y1", True, rel, "parse error: %s" % exc)
        return None

    # y3 — 1.1/1.2 divergent plain scalars, from the composed node tree.
    try:
        for root in yaml.compose_all(text, Loader=Y12Loader):
            if root is None:
                continue
            for node in _walk_nodes(root):
                if (
                    isinstance(node, yaml.ScalarNode)
                    and node.style is None
                    and _AMBIGUOUS_11.match(node.value or "")
                ):
                    rep.add(
                        "y3", strict_ambiguity,
                        "%s:%d" % (rel, node.start_mark.line + 1),
                        "plain scalar %r resolves differently under YAML 1.1 "
                        "— quote it" % node.value,
                    )
    except yaml.YAMLError:
        pass  # already reported by y1

    if not docs:
        return None
    return docs[0] if len(docs) == 1 else docs


def _iter_refs(obj, trail="$"):
    if isinstance(obj, dict):
        for key, val in obj.items():
            if key == "$ref" and isinstance(val, str):
                yield trail, val
            else:
                yield from _iter_refs(val, "%s.%s" % (trail, key))
    elif isinstance(obj, list):
        for i, item in enumerate(obj):
            yield from _iter_refs(item, "%s[%d]" % (trail, i))


def _resolve_pointer(doc, pointer: str) -> bool:
    cur = doc
    for part in pointer.lstrip("#/").split("/"):
        part = part.replace("~1", "/").replace("~0", "~")
        if isinstance(cur, dict) and part in cur:
            cur = cur[part]
        else:
            return False
    return True


def check_openapi(path: str, rel: str, doc: dict, rep: Report) -> None:
    """o1 — structural sanity for OpenAPI documents."""
    info = doc.get("info")
    if not isinstance(info, dict) or not info.get("title") or not info.get("version"):
        rep.add("o1", True, rel, "info.title / info.version missing")
    paths = doc.get("paths")
    if not isinstance(paths, dict) or not paths:
        rep.add("o1", True, rel, "paths missing or empty")
        paths = {}

    op_ids: dict[str, str] = {}
    for route, item in paths.items():
        if not isinstance(item, dict):
            continue
        for method, op in item.items():
            if method not in _HTTP_METHODS or not isinstance(op, dict):
                continue
            where = "%s %s" % (method.upper(), route)
            if not op.get("responses"):
                rep.add("o1", True, rel, "%s has no responses" % where)
            oid = op.get("operationId")
            if oid:
                if oid in op_ids:
                    rep.add("o1", True, rel,
                            "duplicate operationId %r (%s and %s)"
                            % (oid, op_ids[oid], where))
                op_ids[oid] = where

    base = os.path.dirname(path)
    for trail, ref in _iter_refs(doc):
        if ref.startswith("#/"):
            if not _resolve_pointer(doc, ref):
                rep.add("o1", True, rel,
                        "unresolved internal $ref %r at %s" % (ref, trail))
        else:
            file_part = ref.split("#", 1)[0]
            if file_part and not os.path.exists(
                os.path.normpath(os.path.join(base, file_part))
            ):
                rep.add("o1", True, rel,
                        "missing $ref file %r at %s" % (ref, trail))


def check_conformance(rel: str, doc, rep: Report) -> None:
    """c1 — conformance-case registry shape."""
    if doc is None:
        rep.add("c1", False, rel, "registry empty — population pending")
        return
    if not isinstance(doc, dict) or not isinstance(doc.get("cases"), list):
        rep.add("c1", True, rel, "expected a mapping with a 'cases' list")
        return
    seen: set[str] = set()
    for i, row in enumerate(doc["cases"]):
        where = "%s (cases[%d])" % (rel, i)
        if not isinstance(row, dict):
            rep.add("c1", True, where, "case row is not a mapping")
            continue
        missing = _CASE_REQUIRED - row.keys()
        unknown = row.keys() - _CASE_ALLOWED
        if missing:
            rep.add("c1", True, where, "missing keys: %s" % sorted(missing))
        if unknown:
            rep.add("c1", True, where, "unknown keys: %s" % sorted(unknown))
        cid = row.get("id")
        if isinstance(cid, str):
            if not _CASE_ID.match(cid):
                rep.add("c1", True, where, "id %r violates the semantic "
                        "case-ID grammar (ADR-XIFT-CONFORMANCE-IDS-001)" % cid)
            if cid in seen:
                rep.add("c1", True, where, "duplicate case id %r" % cid)
            seen.add(cid)
        elif cid is not None:
            rep.add("c1", True, where, "id must be a string")
        if row.get("status") not in _CASE_STATUS:
            rep.add("c1", True, where,
                    "status must be one of %s" % sorted(_CASE_STATUS))
        src = row.get("normative_source")
        if not (isinstance(src, str) and src) and not (
            isinstance(src, list) and src and all(isinstance(s, str) for s in src)
        ):
            rep.add("c1", True, where,
                    "normative_source must be a non-empty string or list")


# --------------------------------------------------------------------------- #
# Driver.                                                                      #
# --------------------------------------------------------------------------- #

_DEFAULT_GLOBS = (
    "contracts/**/*.yaml", "contracts/**/*.yml",
    "tests/**/*.yaml", "tests/**/*.yml",
)


def main(argv: list[str]) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--root", default=None,
                    help="repo root (default: parent of this script's dir)")
    ap.add_argument("--report", action="store_true",
                    help="print the per-check summary table")
    ap.add_argument("files", nargs="*",
                    help="explicit files (default: contracts/ + tests/ globs)")
    args = ap.parse_args(argv)

    root = os.path.abspath(
        args.root
        or os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
    )
    if args.files:
        targets = [os.path.abspath(f) for f in args.files]
    else:
        targets = []
        for pattern in _DEFAULT_GLOBS:
            targets.extend(
                globmod.glob(os.path.join(root, pattern), recursive=True)
            )
        targets = sorted(set(targets))
    if not targets:
        sys.stderr.write("validate_yaml.py: no YAML files found under %s\n" % root)
        return 2

    rep = Report()
    for path in targets:
        rel = os.path.relpath(path, root)
        try:
            with open(path, encoding="utf-8") as fh:
                text = fh.read()
        except OSError as exc:
            rep.add("y1", True, rel, "unreadable: %s" % exc)
            continue
        doc = check_yaml_level(path, rel, text, rep)
        rel_posix = rel.replace(os.sep, "/")
        if isinstance(doc, dict) and "openapi" in doc:
            check_openapi(path, rel, doc, rep)
        if rel_posix == "tests/compliance/conformance.yaml":
            check_conformance(rel, doc, rep)

    for line in rep.hard + rep.advisory:
        print(line)
    if args.report:
        print("\n--- summary ---")
        print("files scanned: %d (root %s)" % (len(targets), root))
        for check in sorted(rep.counts):
            h, a = rep.counts[check]
            print("  %s: %d hard, %d advisory" % (check, h, a))
        print("TOTAL: %d hard, %d advisory" % (len(rep.hard), len(rep.advisory)))
    return len(rep.hard)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
