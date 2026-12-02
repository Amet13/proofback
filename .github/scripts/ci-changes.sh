#!/usr/bin/env bash
# Which CI jobs a commit needs. Prints `name=true|false` lines for $GITHUB_OUTPUT.
#
# Usage: ci-changes.sh <base-sha> <head-sha>
# An empty or all-zero base (first push, workflow_dispatch, schedule) or a diff that
# cannot be computed selects everything: when unsure, run the job.
set -euo pipefail

base="${1:-}"
head="${2:-HEAD}"

all() {
  for k in rust deps fixtures fuzz perf vscode; do echo "$k=true"; done
}

if [[ -z "$base" || "$base" =~ ^0+$ ]] || ! files=$(git diff --name-only "$base" "$head" 2>/dev/null); then
  all
  exit 0
fi

# This script and the workflow change what runs, so they select everything.
if grep -qE '^(\.github/workflows/rust\.yml|\.github/scripts/ci-changes\.sh)$' <<<"$files"; then
  all
  exit 0
fi

match() { grep -qE "$1" <<<"$files" && echo true || echo false; }

# Rust code, its tests and anything the lint job checks.
echo "rust=$(match '^(crates/|xtask/|fuzz/|fixtures/|Cargo\.(toml|lock)$|deny\.toml$|clippy\.toml$|\.cargo/|site/schema/|packaging/action/|\.github/tests/|\.github/dependabot\.yml$)')"
# Dependency licences and advisories (cargo-deny).
echo "deps=$(match '^(Cargo\.(toml|lock)$|deny\.toml$|(crates/[^/]+|xtask)/Cargo\.toml$)')"
# Fixture PDFs rebuilt with the runner's TeX Live (also weekly, for TeX Live drift).
echo "fixtures=$(match '^(fixtures/|xtask/)')"
# Deterministic fuzzing of the parsers (random fuzzing runs nightly in fuzz.yml).
echo "fuzz=$(match '^(fuzz/|crates/proofback-(synctex|tex|pdf|model)/|Cargo\.lock$)')"
# Performance budgets.
echo "perf=$(match '^(crates/|xtask/|fixtures/generate\.py$|Cargo\.(toml|lock)$)')"
# VS Code extension.
echo "vscode=$(match '^integrations/vscode/')"
