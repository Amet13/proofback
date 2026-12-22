# shellcheck shell=bash
# What the shared automation scripts (paper-pipeline/shared) need to know about this repository.
# Paths that end up in a release: a change elsewhere is not worth one.
SHIPPED_PATHS='^(crates/|Cargo\.(toml|lock)$|packaging/|integrations/|site/schema/|action\.yml$|xtask/)'
# Paths the website is built from.
PAGES_PATHS='^(site|tools|crates|xtask|npm|fixtures)/|^Cargo\.(toml|lock)$'
