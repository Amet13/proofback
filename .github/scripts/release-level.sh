#!/usr/bin/env bash
# Decides the next release from CHANGELOG.md and the commits since the last tag.
# Prints "none", "patch" or "minor" (never "major": the release-readiness agent starts a major release, see RELEASING.md).
#
#   .github/scripts/release-level.sh [changelog] [last tag]
#
# "none" when the `## Unreleased` section has no entries, or when no shipped file
# changed since the tag. "minor" when Unreleased has an `### Added` heading, else "patch".
set -euo pipefail
changelog="${1:-CHANGELOG.md}"
tag="${2:-$(git describe --tags --abbrev=0 2>/dev/null || true)}"

section="$(awk '/^## Unreleased/{on=1; next} /^## /{on=0} on' "$changelog")"
if ! grep -qE '^- ' <<< "$section"; then
  echo none
  exit 0
fi
if [ -n "$tag" ] && ! git diff --name-only "$tag" HEAD |
  grep -qE '^(crates/|Cargo\.(toml|lock)$|packaging/|integrations/|site/schema/|action\.yml$|xtask/)'; then
  echo none
  exit 0
fi
if grep -q '^### Added' <<< "$section"; then echo minor; else echo patch; fi
