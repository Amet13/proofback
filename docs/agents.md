# Using proofback with coding agents

proofback's core is deterministic and works offline. Agents use it through the MCP
server or the CLI's `--json` output; AI is never required.

## MCP server

```bash
proofback mcp
```

Speaks MCP over stdio (protocol versions 2025-11-25, 2025-06-18, 2025-03-26 and
2024-11-05). Tools:

| Tool | What it does |
|---|---|
| `list_items` | Items, filtered by status, round, file or kind |
| `get_item` | One item with its source range, excerpt and surrounding lines |
| `propose_patch` | Validates an edit (`new_text`, a unified `diff`, or the reviewer's suggestion) and returns the diff; writes nothing |
| `apply_patch` | Writes the last validated proposal for that item |
| `resolve_item` | Sets status and/or adds a reply, with the same guard rails as the CLI |
| `sync` | Re-anchors items after edits |
| `export` | Markdown checklist, response letter (Markdown or LaTeX) or SARIF |

Guard rails:

- Reviewer text is only ever inside `untrusted_reviewer_text`.
- A patch must be proposed and validated against the anchored range before it can be
  applied, and only that exact proposal is applied.
- An edit can only be marked `done` once its anchored text changed; comments and
  questions need a reply. Agents cannot force `done`.
- No tool runs commands or touches files outside the project.

### Configuration

Claude Code (from the project directory):

```bash
claude mcp add proofback -- proofback mcp
```

Or install the plugin, which adds the server and a review skill:

```bash
/plugin marketplace add Amet13/proofback
/plugin install proofback@proofback
```

Codex (`~/.codex/config.toml`):

```toml
[mcp_servers.proofback]
command = "proofback"
args = ["mcp"]
```

Cursor (`.cursor/mcp.json`):

```json
{ "mcpServers": { "proofback": { "command": "proofback", "args": ["mcp"] } } }
```

## Agent kit

| File | For |
|---|---|
| `integrations/skills/proofback-review/SKILL.md` | Any agent that reads Agent Skills |
| `integrations/claude-code/` | Claude Code plugin (skill and MCP server) |
| `integrations/cursor/proofback.mdc` | Cursor project rule |
| `integrations/AGENTS.snippet.md` | Paste into your project's `AGENTS.md` |

## With overfull

[overfull](https://github.com/Amet13/overfull) checks a paper before it is sent;
proofback starts after a reviewer read it. They share conventions, not code:
proofback never runs overfull (plan §8, decision D-01).
The handoffs:

| Step | What happens |
|---|---|
| `proofback apply`, `proofback sync` | When they change at least one item and the project has `overfull.yml`, the human output ends with `Next: run "overfull check" before you send the new draft.` Never with `--json` or `--quiet`; `hints = false` in `.proofback/config.toml` turns it off. |
| New references | Add each with `overfull cite`, not by hand. |
| End of a round | `overfull check --json`; report each error. |
| Changes PDF | `overfull diff --base <commit>` makes it. The base is the reviewed draft: `round.source.commit` in `.proofback/rounds/<round>.json`. Then `proofback letter --diff-pdf <file>` names it in the letter. |
| Before uploading a source package | Run `overfull check --profile arxiv` (or the venue's profile) and leave out every path its `review-records-in-source` rule reports: `.proofback/`, the `*-answered.pdf` that `proofback answer` writes, and review notes. For peer review, import with `--anonymize-authors`: without it, overfull reports `.proofback/` as an error under anonymous profiles. |

`--diff-pdf` must name an existing file inside the project root; otherwise
`letter` exits with code 3. Without `--diff-pdf`, in a project with `overfull.yml`,
`letter` prints the `overfull diff` command with the round's commit on stderr.

```bash
overfull diff --base "$(jq -r .round.source.commit .proofback/rounds/r1.json)"
proofback letter --format latex --diff-pdf diff.pdf > response.tex
```

The agent kit carries the same steps and tells the agent to skip them, and say so
once, when `overfull` is not installed.

## Optional built-in suggestions

See `proofback suggest --help`. Off by default; see the plan, section 8.
