# `tools/` — repository tooling

## `validate_yaml.py`

YAML 1.2 validation gate for the protocol artifacts (`contracts/**`,
`tests/**`). XIFT requires YAML 1.2-compliant parsing for protocol
YAML (the YAML 1.1 "Norway problem" corrupts opaque IDs); this tool
parses with YAML 1.2 core-schema semantics on top of PyYAML and adds
structural checks.

Checks: `y1` parse, `y2` duplicate mapping keys (hard), `y3` plain
scalars that resolve differently under YAML 1.1 (hard in
`tests/compliance/`, advisory elsewhere), `o1` OpenAPI sanity
(info/paths/responses, unique `operationId`s, `$ref` resolution),
`c1` conformance-registry shape (`tests/compliance/conformance.yaml`:
`cases` rows, semantic case-ID grammar per ADR-XIFT-CONFORMANCE-IDS-001,
unique IDs), `b1` public-boundary tokens. **Exit code** = number of
hard violations.

Requires PyYAML. Runs in CI as `.github/workflows/yaml-gate.yml`.

```sh
python3 tools/validate_yaml.py --report            # default file set
python3 tools/validate_yaml.py FILE [FILE ...]     # explicit files
```

## `validate_error_model.py`

Error-model / category-registry linter. Checks that every error
`category` (`layer:domain:sub_category`) and numeric `code` across the
specs, schemas, and the registry stay mutually consistent: category
grammar, per-layer numeric bands, category↔code pairing, orphan and
multi-domain detection, and cross-checks against `xift-error-taxonomy.md`
and the per-extension JSON Schemas.

This file is the **canonical** copy of the linter. The governing
decisions are cited by ID (ADR-XIFT-ERROR-MODEL-001 / -SIGNING-001 /
-MIGRATION-001).

Python 3 standard library only (`jsonschema` is an optional extra used by
the schema sub-check). Each check is tagged `[subset]` (registry-
independent) or `[registry]` (full mode). **Exit code** = number of hard
violations.

| Argument | Effect |
|---|---|
| `--registry PATH` | Full mode: path to `xift-error-taxonomy.md`. |
| `--no-registry` | Subset mode: registry-independent checks only. Mutually exclusive with `--registry`. |
| `--docs GLOB [GLOB ...]` | **Required.** Doc globs to scan (recursive `**` supported). |
| `--schemas DIR` | Extension JSON-schema directory (full mode only). |
| `--warn-only CHECK[,CHECK...]` | Comma list of checks downgraded to advisory. Default: `severity,availability`. |
| `--report` | Print a per-check summary even when clean. |

Full mode against this repo:

```sh
python3 tools/validate_error_model.py \
  --registry spec/xift-error-taxonomy.md \
  --docs 'spec/**/*.md' \
  --schemas contracts/schemas/extensions --report
```
