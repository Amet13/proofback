#!/usr/bin/env bash
# The files an unattended merge must not change, shared by label-agent.sh (which decides
# whether to add the `automerge` label) and automerge.sh (which re-checks at merge time,
# because the label stays on a pull request after later pushes). Sourced, not run.
#
# PROTECTED_ALL: nobody but Dependabot may change these without a person merging.
# PROTECTED_AGENT: also protected for the owner's own (agent) pull requests; the repository's
# workflows legitimately change some of them (pin updates, release manifests).
PROTECTED_ALL='^(\.github/|scripts/lockfile-prereleases\.mjs$|\.npmrc$|\.yarnrc\.yml$|deny\.toml$|\.cargo/config\.toml$|rust-toolchain\.toml$|action\.yml$|(packaging/)?install\.(sh|ps1)$|\.husky/)'
PROTECTED_AGENT='^(docker/Dockerfile$|flake\.nix$|server\.json$|SECURITY\.md$|Formula/|bucket/)'

# pnpm-workspace.yaml also carries harmless overrides that security fixes change. Everything
# outside its top-level `overrides:` block (release age, build scripts, trust policy, package
# lists) is a trust setting: the file is compared without that block, base against head.
# Returns 0 (changed, or could not be compared) so callers fail closed.
#   pnpm_trust_changed <pull request number> <head sha> <changed files>
pnpm_trust_changed() {
  local pr="$1" sha="$2" files="$3" base_ref head_cfg base_cfg
  grep -qx 'pnpm-workspace.yaml' <<< "$files" || return 1
  strip() { awk '/^overrides:/ { skip = 1; next } skip && /^[^ #]/ { skip = 0 } !skip'; }
  base_ref="$(gh api "repos/$GH_REPO/pulls/$pr" --jq .base.sha)" || return 0
  head_cfg="$(gh api "repos/$GH_REPO/contents/pnpm-workspace.yaml?ref=$sha" -H 'Accept: application/vnd.github.raw+json' | strip)" || return 0
  base_cfg="$(gh api "repos/$GH_REPO/contents/pnpm-workspace.yaml?ref=$base_ref" -H 'Accept: application/vnd.github.raw+json' | strip)" || return 0
  [ -n "$base_ref" ] && [ "$head_cfg" = "$base_cfg" ] && return 1
  return 0
}
