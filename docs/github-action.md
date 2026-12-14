# GitHub Action

The action imports a review PDF committed to the repository, writes a job summary,
optionally uploads SARIF to code scanning, and can post the items as a pull-request
review.

Posting comments needs a write token, which a pull request from a fork must never
get. So the work is split in two workflows: `import` runs on the pull request with
a read-only token, and `comment` runs afterwards through `workflow_run` with
`pull-requests: write`.

## Import (on the pull request)

```yaml
# .github/workflows/review-import.yml
name: Review import
on:
  pull_request:
    paths: ["reviews/**.pdf"]
permissions:
  contents: read
jobs:
  import:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: Amet13/proofback@v1.1.0
        with:
          pdf: reviews/supervisor-ch3.pdf
          synctex: build/main.synctex.gz
      - uses: actions/upload-artifact@v4
        with:
          name: proofback-review
          path: proofback-review.json
```

## Comment (after the import finished)

```yaml
# .github/workflows/review-comment.yml
name: Review comments
on:
  workflow_run:
    workflows: ["Review import"]
    types: [completed]
permissions:
  contents: read
  pull-requests: write
  actions: read
jobs:
  comment:
    if: github.event.workflow_run.conclusion == 'success'
    runs-on: ubuntu-latest
    steps:
      - uses: actions/download-artifact@v4
        with:
          name: proofback-review
          run-id: ${{ github.event.workflow_run.id }}
          github-token: ${{ github.token }}
      - uses: Amet13/proofback@v1.1.0
        with:
          mode: comment
```

Items on lines that are part of the pull request's diff become inline comments; the
rest are listed in the review body with links to the exact lines. Reviewer text is
always quoted, never interpreted.

## Inputs

| Input | Default | Meaning |
|---|---|---|
| `mode` | `import` | `import` or `comment` |
| `pdf` | | Annotated PDF (import) |
| `synctex` | auto | SyncTeX file of the build the reviewer read |
| `round` | date + name | Round name |
| `working-directory` | `.` | LaTeX project directory |
| `version` | `latest` | proofback release to install |
| `fail-on-open` | `false` | Fail when open items remain |
| `annotate` | `true` | Show each open item as a warning on its source line (first 50) |
| `upload-sarif` | `false` | Upload to code scanning (`security-events: write`) |
| `review-file` | `proofback-review.json` | Hand-over file between the two jobs |

Outputs: `items`, `open`, `sarif`.

In production, pin actions by commit SHA rather than tag.

## Gate a pull request on unanswered review points

Commit `.proofback/` with your answers, then add one step after the build and overfull checks:

```yaml
- name: Install proofback
  run: |
    curl -fsSL https://raw.githubusercontent.com/Amet13/proofback/main/packaging/install.sh | sh
    echo "$HOME/.local/bin" >> "$GITHUB_PATH"
- run: proofback status --fail-on any
```

`--fail-on open` fails while any point is open or under discussion. `--fail-on stale` fails when a reply was written for source text that has since been deleted (for example "fixed in Section 3" after Section 3 was removed). `--fail-on mandatory` fails only while a required change from the meta-review is unanswered (import it with `import --reviews`). `proofback promises --fail-on open` gates a camera-ready job on the things you promised in the rebuttal ("we will add the ablation"): it fails until each is marked done with `proofback promises --done <ID>`. Run it next to overfull's Action so one check says both that the paper builds and meets the rules and that every reviewer point is dealt with.
