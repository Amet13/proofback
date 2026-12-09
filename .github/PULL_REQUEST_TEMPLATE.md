## Summary

What changed and why.

## Checks

- [ ] `cargo fmt --all --check` and `cargo clippy --workspace --all-targets -- -D warnings` pass
- [ ] `PROOFBACK_REQUIRE_PDFIUM=1 cargo test --workspace` passes; accuracy gates untouched
- [ ] New behavior has a test or fixture
- [ ] `docs/reference.md` updated if commands or matching changed
- [ ] `CHANGELOG.md` has a line under Unreleased if the change is user-visible
