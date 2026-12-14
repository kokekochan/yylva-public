## Summary

<!-- What changed and why? -->

## Verification

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --workspace --all-targets --locked -- -D warnings`
- [ ] `cargo test --workspace --all-targets --locked`
- [ ] `bash tests/e2e/vertical-slice.sh`
- [ ] Docs/HANDOFF updated where needed

## Safety

- [ ] No credentials, personal paths, private transcripts or runtime state
- [ ] No unrelated changes
- [ ] Migration impact documented, if any

## Notes

<!-- Screenshots, benchmark results, or follow-ups. -->
