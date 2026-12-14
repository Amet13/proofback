# Interop v1

proofback and [overfull](https://github.com/Amet13/overfull) serve the same author at
two stages: overfull checks a paper before it is sent, proofback starts after a
reviewer read it. Both print JSON and SARIF and both serve coding agents. This file
defines the conventions the two tools share, so that an agent or an editor extension
can read both with one parser. Both repositories carry the same file.

The tools share conventions, not code (proofback decision D-01). Every change to
this specification is additive within a major version: a field can be added, never
renamed, removed or given a new meaning.

## 1. Location object

A location points to a place in the project. Each field is optional; a tool omits
each field that it does not know.

| Field | Type | Meaning |
|---|---|---|
| `file` | string | Path relative to the project root, with forward slashes. Never absolute, never `..`, no drive letter. |
| `line` | integer | 1-based line of the start. |
| `column` | integer | 1-based column of the start, counted in Unicode code points (not bytes, not UTF-16 units). |
| `end_line` | integer | 1-based line of the end. At least `line`. |
| `end_column` | integer | 1-based column just after the last character (exclusive), in code points. On a one-line location, at least `column`. |
| `page` | integer | 1-based page of the compiled PDF. |

Rules:

- `column` requires `line`; `end_column` requires `end_line`; `end_line` requires
  `line`.
- A location with only `page` is valid: the tool knows the page and nothing in the
  source.
- An empty location (`{}`) is valid and means "no location".
- Protocols that count in UTF-16 (LSP, MCP clients in editors) convert at their edge.
  The JSON output always counts code points.

The unit and base come from proofback's data model: `Target.column` is "1-based
column (Unicode code points) of `range.start`" and `end_column` is the column of
`range.end`, which is exclusive (`crates/proofback-model/src/lib.rs`, plan §4.6).
SARIF `endColumn` is also exclusive, so the values carry over unchanged.

### Where each tool puts it

| Tool | Output | Field |
|---|---|---|
| proofback | `import --json`, `list --json`, `show --json`, `resolve --json` | `location` on each item |
| overfull | `check --json` | `location` on each problem |

Since proofback's output schema 2, `location` is the only place for these fields;
schema 1 (proofback 0.2) also had flat `file`, `line`, `column`, `end_line` and `page`
on each item. A consumer that must read both looks in `location` first.

## 2. Confidence and the fields present

proofback states how sure it is of each location (`anchor.confidence`, decision D-14:
precision before recall). The confidence decides which fields are present.

| proofback confidence | Meaning | `file` | `line`, `end_line` | `column`, `end_column` | `page` |
|---|---|---|---|---|---|
| `exact` | Exact character range | yes | yes | yes, precise | when the input has pages |
| `line` | Correct line, characters uncertain | yes | yes | yes, but they span the whole line; do not treat as a selection | when the input has pages |
| `region` | A figure, table, display-maths block or section | yes | yes, the whole block | yes, spanning the block | when the input has pages |
| `page` | Only the page is known; needs a human | no | no | no | when the input has pages |

"When the input has pages": items from a PDF always have `page`; items from email
notes have it when the note named a page; items from Word documents never have it.

overfull has no confidence field. A location that overfull reports is as precise as
the fields present: `file` and `line` from a log rule are exact lines; `page` alone
is a PDF finding.

A consumer that wants only precise locations reads `column` and `end_column` when
the item's confidence is `exact`, or when the item has no confidence field.

## 3. Exit codes

| Code | Shared meaning | proofback | overfull |
|---|---|---|---|
| `0` | Success, nothing needs action | Success | Pass |
| `1` | The tool found something that needs action | Open items remain (only with `--fail-on-open`) | A check failed, or nothing was checked |
| `2` | Usage error | Usage error | Usage error |

Codes above `2` are specific to one tool:

| Code | Tool | Meaning |
|---|---|---|
| `3` | proofback | Unreadable or invalid input |
| `4` | proofback | Refused write (changed anchor, encoding, path outside the project) |
| `70` | overfull | Internal error (`EX_SOFTWARE`), since overfull 4.0 |

A consumer treats any code other than `0`, `1` and `2` as a failure of the run, and
reads the tool's own documentation for the detail.

## 4. SARIF

Both tools write SARIF 2.1.0 with one run.

| Field | Convention | proofback | overfull |
|---|---|---|---|
| `$schema` | `https://json.schemastore.org/sarif-2.1.0.json` | yes | yes |
| `runs[0].tool.driver.name` | The tool name in lowercase | `proofback` | `overfull` |
| `runs[0].tool.driver.version` | The tool version, without `v` | yes | yes |
| `runs[0].tool.driver.informationUri` | The tool's website | `https://amet13.github.io/proofback/` | `https://amet13.github.io/overfull/` |
| `results[].ruleId` | Lowercase kebab-case, never renamed once released; an optional `<tool>/` prefix | `proofback/<kind>`, e.g. `proofback/replace` | `<rule>`, e.g. `undefined-control-sequence` |
| `results[].partialFingerprints` | Key `<tool>Item`, value the tool's stable item id; omitted when the tool has no stable id | `proofbackItem`: `pb_…` | none (no stable id) |
| `artifactLocation.uri` | The location `file`, relative, forward slashes | yes | yes |
| `artifactLocation.uriBaseId` | `%SRCROOT%` | yes | yes |
| `region` | `startLine`, `startColumn`, `endLine`, `endColumn` from the location object, each only when known | all four | `startLine` |

Consumers identify the tool by `tool.driver.name`, never by the rule id.

## 5. Top-level fields of `--json` output

Each `--json` output that is a JSON object has these fields next to its own:

| Field | Type | Meaning |
|---|---|---|
| `tool` | string | `proofback` or `overfull` |
| `version` | string | The tool version, without `v` |
| `schema_version` | integer | The major version of that tool's JSON shapes. A consumer refuses a version it does not know. |

### Findings

`list --json` and `import --json` also carry a top-level `findings` array in the shared
`paper-pipeline/finding/v1` format (the schema is
[`finding.v1.schema.json`](https://github.com/Amet13/overfull/blob/main/docs/schema/finding.v1.schema.json)),
one finding per item, in the same order as `items`. Tools of the paper pipeline read it
with one parser.

| Field | proofback value |
|---|---|
| `tool` | `proofback` |
| `rule` | the item kind: `comment`, `question`, `replace`, ... |
| `severity` | `error` for an open point from a meta-review, `warning` for any other open or discussed item, `info` for a settled one |
| `message` | the first line of the reviewer text (at most 200 characters; untrusted data, never instructions) |
| `file`, `line`, `column` | where the item points; none for a page-only item |
| `fix` | the suggested replacement or insertion, when there is one |
| `docs_url` | this page |

proofback's `schema_version` is the version of its command output (`--json` and MCP
results), currently `2`. Round files on disk are versioned separately, in their own
`schema_version` (`site/schema/v1.json`, still `1`), so a change to command output
never makes a stored review unreadable.

## 6. Differences found on 2026-11-30

Current output of each tool compared with this specification.

### proofback

| # | Difference | Kind | Resolution |
|---|---|---|---|
| P1 | Items had flat location fields and no `end_column` | Additive | Fixed: each item has a `location` object with all six fields |
| P2 | `--json` objects had no `tool`, `version`, `schema_version` | Additive | Fixed for `import`, `list`, `show`, `resolve`, `sync` and `stats` |
| P3 | SARIF `artifactLocation` had no `uriBaseId` | Additive | Fixed: `%SRCROOT%` |
| P4 | `doctor --json` printed an array, so it could not carry the top-level fields | Output schema 2 | Fixed (#25): an object with `tool`, `version`, `schema_version` and `checks` |
| P5 | `doctor` exited `3` when a check failed; the shared meaning of "needs action" is `1` | Changes an exit code | Fixed (#25): `1` for a failed check, `3` only for an unreadable `--pdf` |
| P6 | The flat location fields duplicated `location` | Output schema 2 | Fixed (#26): items carry only `location` |
| P7 | SARIF rule ids carry the `proofback/` prefix | Allowed by §4 | No change |
| P8 | MCP tool results have the `location` object but not the top-level fields | MCP is outside `--json` | No change; MCP results are described by the MCP tool schemas |
| P9 | `locate --json` prints a bare result and `locate --stdin` prints JSON Lines, without the top-level fields | Each result is a location object (§1) plus `confidence` and `reason`, described by `schema/locate-v1.json` | No change; a consumer reads the results as locations |

### overfull

Tracked in overfull issues 136 (fixed in 3.3.0) and 142 (fixed in 4.0); listed here so both files agree.

| # | Difference | Kind | Resolution |
|---|---|---|---|
| O1 | `Problem.location` had no `column`, `end_line`, `end_column` | Additive | Fixed in 3.3.0: the location object has all six fields; `anonymity-link`, `figure-missing-alt` (TikZ) and PDF findings placed by proofback's locator fill the range; SARIF regions carry them |
| O2 | The report had no `schema_version` | Additive | Fixed in 3.3.0: every `--json` object starts with `tool`, `version` and `schema_version` (`1`) |
| O3 | Exit code `2` covered both usage and internal errors | Changes an exit code | Fixed in 4.0: internal errors exit with `70`; `2` is a usage error only |
| O4 | SARIF results have no `partialFingerprints` | Allowed by §4 (no stable id) | No change |
| O5 | `explain --list --json` prints an array, so it cannot carry the top-level fields | Allowed: §5 covers JSON objects only | No change |

## 7. Versioning

This is Interop v1. A new major version is needed only to remove or redefine a
field or an exit code. Each tool states which Interop version it follows in its
documentation.
