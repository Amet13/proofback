#!/usr/bin/env bash
# `release.sh bump <level|x.y.z>`, as release-pr.sh calls it: sets the version everywhere,
# dates the changelog and prints the new version last.
set -euo pipefail
[ "${1:-}" = bump ] || { echo "usage: release.sh bump <level|x.y.z>" >&2; exit 2; }
cargo xtask bump "${2:?level or version}" >&2
sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1
