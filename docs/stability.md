# Stability

From 1.0, proofback follows [Semantic Versioning](https://semver.org/) for the
interfaces below. A change that breaks one of them needs a new major version; an
addition (a new command, flag, field or MCP tool) is a minor version. Anything not
listed here may change in any release.

## What is covered

| Interface | What stays stable | Where it is defined |
|---|---|---|
| Command line | Command and flag names and meanings; exit codes `0` success, `1` needs action, `2` usage error, `3` unreadable or invalid input, `4` refused write | `proofback --help`, [`reference.md`](reference.md#commands) |
| Command JSON (`--json`, MCP results) | Output schema `2`: every object carries `tool`, `version` and `schema_version`; fields are never removed, renamed or given a new meaning; new fields can appear | [`interop.md`](interop.md), [`agents.md`](agents.md) |
| Round files (`.proofback/rounds/*.json`) | Schema `1`, frozen: every 1.x release reads and writes it unchanged | [`site/schema/v1.json`](../site/schema/v1.json) |
| Locator | Query and result shapes | [`site/schema/locate-v1.json`](../site/schema/locate-v1.json) |
| Node package | `load`, `importReview`, `patch`, `exportRound`, `answer`, `resolveItem`, `locate` and their argument and result shapes | [`npm/README.md`](../npm/README.md), `npm/lib/index.d.ts` |
| MCP server | Tool names (`list_items`, `get_item`, `propose_patch`, `apply_patch`, `resolve_item`, `sync`, `export`) and their arguments | [`agents.md`](agents.md) |
| Interop with overfull | Interop v1: the location object, shared exit codes, SARIF conventions | [`interop.md`](interop.md) |
| Release files | `proofback-node.tgz`, `proofback-vscode.vsix`, `install.sh`, `install.ps1`, and one archive per platform | [`releasing.md`](releasing.md) |
| `.proofback/config.toml` | Existing keys keep their meaning; files written by an older 1.x release still load | [`reference.md`](reference.md#files) |

## What is not covered

- Human-readable output: wording, tables, colours and hints may change.
- Accuracy: individual results can change as matching improves. The gates in
  [`reference.md`](reference.md#accuracy) (wrong anchors under 1%,
  exact-range rates) only get stricter.
- Rust crates: they are not published and have no stable Rust API.
- The website, the browser app's layout, and the VS Code extension's interface.

## How breaking changes happen

1. A deprecation is announced in `CHANGELOG.md` at least one minor release before the
   removal, and the old form keeps working until the next major version.
2. A new major version lists every break under "Breaking changes" in the changelog.
3. Round files never change incompatibly within a major version. If a future major
   version needs a new round-file schema, it reads schema 1 files and converts them.

The two published schema files are pinned by a test
(`crates/proofback-model/tests/frozen_schemas.rs`): changing either one fails CI
until the change is reviewed against this page.
