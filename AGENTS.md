# Buffer CLI development

This is a Rust 2024 CLI for Buffer's current GraphQL API.

- Keep `BUFFER_API_KEY` in the environment. Never print, log, commit, or place it in command arguments.
- Keep stdout clean: results only. Diagnostics belong on stderr.
- Preserve both human output and stable `--json` output for wrapped commands.
- Mutations must continue to support `--dry-run`; deletion must continue to require `--yes`; raw GraphQL mutations must continue to require `--allow-mutation`.
- Buffer's schema changes frequently. Confirm API changes against the live introspection schema or official documentation before changing queries.
- Use array-based `AssetInput` values (`[{"image":{"url":"..."}}]`), not Buffer's retired legacy assets object.

Before handing off changes, run:

```sh
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```
