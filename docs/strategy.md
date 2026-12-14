# Paper pipeline: product strategy

Status: agreed 2026-12-12. Canonical copy: `docs/strategy.md` in each of the four repos. Update all four together.

## 1. The problem

An ML paper loses points, time or acceptance in five avoidable ways. None needs judgment to catch; all need discipline that deadline week removes.

| # | Failure | Where it hurts | Today's answer |
|---|---|---|---|
| 1 | A number in the text, table or abstract no longer matches the final run | Review ("results inconsistent"), camera-ready errata | Copy-paste, hand-written macros, scripts per lab |
| 2 | Submission is desk-rejected on form: page limit, modified style file, anonymity leak, `??`, invented or retracted references | Hours before deadline | Venue checklists, a colleague, Overleaf warnings |
| 3 | Reviewer comments are scattered over PDFs and emails, and replies are not tied to source edits | Rebuttal week | Spreadsheets, manual searching |
| 4 | Camera-ready or arXiv upload fails or leaks: comments with private notes, unflattened source, wrong files, metadata | Public, permanent | arxiv-latex-cleaner, latex2arxiv-style scripts, trial uploads |
| 5 | Each of the above is solved by a different ad-hoc script that nobody maintains and agents cannot call reliably | Every paper, every lab | Folklore |

Evidence the pain is real and growing: NeurIPS 2025 accepted papers contained fabricated citations, so venues now check references ([study](https://arxiv.org/abs/2602.05930)); arXiv sources routinely leak comments and private data ([study](https://arxiv.org/pdf/2604.20927)); practitioners write blog posts on never transcribing numbers by hand ([example](https://dmshanmugam.github.io/2025/10/25/NTN.html)); coding agents now write much of the LaTeX and need deterministic checks around them.

## 2. Who it is for

Primary: ML researchers (PhD students, postdocs, industry labs) writing for NeurIPS, ICLR, ICML, CVPR, ACL and arXiv, in Overleaf or git, increasingly with a coding agent. They submit 2 to 6 papers a year, work in deadline crunch, and distrust anything that uploads their unpublished paper.
Secondary: theses and journals (overfull and proofback already cover them), workshop organizers and labs who want one gate in CI.

## 3. Positioning

One sentence: **A set of small, offline, deterministic tools that take a LaTeX paper from experiment to camera-ready without a silent mistake.**

Principles, shared by all four tools (these are the product):

1. Offline and private by default. No telemetry, no accounts. Network lookups (reference checks) are explicit and documented.
2. Fixed rules, no model decides. A model may write the paper; it never decides a check. Output states "unknown" rather than guess.
3. One contract: `file:line  rule-id  message`, `--json`, exit codes 0/1/2, stable rule ids, plain config in the repo root, one GitHub Action each.
4. Each tool works alone and is worth installing alone; together they cover the lifecycle.
5. Agent-ready: every tool is callable by a coding agent with predictable output and documented safe use.

Against alternatives:

- Overleaf checks and venue style files: form only, inside one editor, no CI, no references. We complement them and work on the exported source.
- arxiv-latex-cleaner, latex2arxiv, texlive `chktex`/`lacheck`: one narrow job each, no lifecycle, no stable machine contract. We borrow the good ideas (see arXiv's TeX rules) and unify them.
- Hallucinated-citation checkers (e.g. [HalluCiteChecker](https://arxiv.org/pdf/2604.26835)): research tools for one failure. overfull does this inside a full preflight, with venue rules.
- Experiment trackers (W&B, MLflow) and notebook/Quarto-style pipelines: great for results, but they want you to move the paper into their system. paperlock leaves the paper in LaTeX and only binds numbers.
- LLM review/"paper polish" services: upload your paper, get opinions. We are the opposite: local, deterministic, no opinions.

Moat: venue profiles with sources and check dates (a maintenance routine, run by scheduled agents), a stable cross-tool contract, and being the thing agents already know how to call.

## 4. How the four tools fit

```text
experiment ─► paperlock ─► overfull ─► (reviews) proofback ─► shipout ─► arXiv / camera-ready
```

| Tool | Stage | Core promise | Status |
|---|---|---|---|
| paperlock | Results into paper | Every number in the paper matches the run that produced it | New: first slice |
| overfull | Before submit | It builds, references are real, it meets the venue's rules | Released, mature |
| proofback | After reviews | Each reviewer mark maps to a source line; replies are tracked | Released, mature |
| shipout | Camera-ready | Flat, clean, anonymous-or-not bundle for venue and arXiv | New: first slice |

Integration surface, in priority order:

1. **Shared finding format** (JSON schema `paper-pipeline/finding/v1`: tool, rule, severity, file, line, message, fix hint, docs url). One schema file, versioned, vendored in each repo, validated in each repo's CI. Lets one dashboard, one SARIF export and one agent skill serve all four.
2. **One GitHub Action surface** with identical inputs (`path`, `main`, `json`, `sarif`, `fail-on`), plus a composite "paper-pipeline" workflow template that runs whichever tools are configured.
3. **SARIF output** so findings show up as GitHub code-scanning annotations on PRs.
4. **Agent surface**: the same skill/MCP conventions in every repo (overfull and proofback already ship these); a single "paper pipeline" skill that tells an agent the order to run tools and how to read findings.
5. **Web**: each tool keeps its own GitHub Pages site; all four share a header strip linking the sibling tools and the "From draft to camera-ready" guide (lives in overfull's site). The browser check (overfull) and browser app (proofback) are the zero-install entry points; paperlock and shipout get a browser demo later if reach justifies it.
6. **Template repo**: a venue-ready paper template with `overfull.yml`, `paperlock.toml`, CI and Action wired up, submitted to the Overleaf gallery. It is the best acquisition channel and the best integration test.

Brand: no new umbrella brand. The descriptive name is "the paper pipeline"; each tool keeps its own name and a one-line "Part of the paper pipeline" cross-link. A separate brand would need a domain and a GitHub org for no benefit at this size. Revisit if the four sites reach 10k monthly visitors combined.

## 5. Roadmap

Milestone names are outcomes. Rough timing is in weeks from 2026-12-12; scheduled agents build, so scope is the constraint, not dates.

### M1 Foundations (weeks 0-3)

- Shared finding schema v1 and docs (this strategy, conventions page).
- paperlock: results bindings for JSON/CSV, `check` and `sync`, tables and macros, release pipeline, Action.
- shipout: `check` (comments, anonymity, flat source), `pack` (flatten, strip, bundle), release pipeline, Action.
- Cross-links and the shared header strip in all four sites and READMEs.
- Release pipelines, binaries, install scripts for paperlock and shipout matching overfull/proofback.

### M2 Integrated flow (weeks 3-8)

- SARIF output in all four. `fail-on` severity in all four Actions.
- Composite workflow template and Overleaf-gallery template repo.
- shipout: venue profiles (NeurIPS, ICLR, ICML, CVPR, ACL), arXiv metadata and license check, clean-build verification of the packed bundle.
- paperlock: W&B and MLflow run export import, figure binding (figure hash vs run id).
- overfull: leftover edit marks, deeper anonymity, required sections per venue (issues already open).
- proofback: OpenReview-style rebuttal workspace, review-point CI gate.

### M3 Reach and trust (weeks 8-16)

- Launch posts timed to deadlines (ICML late Jan, ARR, NeurIPS May); awesome-list PRs; GitHub Marketplace; pre-commit hooks; VS Code and Open VSX for proofback.
- JOSS paper and Zenodo DOI for the pipeline as a whole.
- Corpus tests: run all tools on a public set of real arXiv sources; publish false-positive rates.

### M4 Self-improving (ongoing)

- Monthly venue-profile freshness agent per tool (sources re-checked, dates updated).
- A "rule request" intake: issues labelled `rule-idea` are triaged by an agent weekly into a ranked list.
- Telemetry-free feedback loop: opt-in `--report` that prints an issue template with anonymized rule ids; users paste it themselves.

## 6. Success metrics

No telemetry means we measure from public signals only.

- Adoption: GitHub stars, release downloads (per tool, per OS), Action uses (GitHub dependents), npm/crates/PyPI installs where applicable, GitHub traffic API sampled weekly.
- Reach: number of venues/labs/templates referencing a tool; awesome-list inclusions.
- Quality: false-positive rate on the corpus (target under 2% per rule at `error` severity); time-to-fix for reported false positives (target 7 days); share of rules with a documented source and check date (target 100%).
- Integration: number of repos using two or more tools in one workflow (GitHub code search weekly).
- Health: CI green on main, median PR-to-merge time, open agent-authored issues age.

Review monthly in a rolling doc maintained by the scheduled agents.

## 7. Risks

- Venue rules change: mitigated by dated, sourced profiles and monthly freshness runs.
- False positives erode trust: severity levels, per-rule disable, corpus tests, "unknown" rather than guess.
- Four small tools look like sprawl: shared contract and a single guide page; treat them as one product with four entry points.
- Maintainer bandwidth (one person plus agents): free-tier CI discipline, automerge on green, security guards unchanged.
- Name collisions for the new tools: check before any marketplace listing; renaming is cheap at this stage.

## 8. Work breakdown

Concrete issues are filed in each repo with the label `pipeline` and a milestone name (M1 to M4) and are authored by agents, so scheduled agents can pick them up. Cross-cutting items are filed in paperlock (the home of shared conventions) and referenced from the others.
