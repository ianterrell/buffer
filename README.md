# buffer (Rust CLI)

A small Rust command-line client for Buffer's current GraphQL API. It reads accounts, organizations, channels, scheduled/sent/draft posts; creates queued, immediate, next, scheduled, and draft posts; edits, moves, and deletes posts; and provides a guarded raw GraphQL escape hatch.

It follows the neighboring `omniapp` CLI's core choices where they fit: Rust 2024, Clap, Tokio, Serde, `anyhow`, human output, and a global JSON mode.

## Build and install on your PATH

```sh
cd /Users/ian/src/personal/tools/buffer
cargo build --release

export PATH="/Users/ian/src/personal/tools/buffer/target/release:$PATH"
```

To make that permanent, add the `export PATH=...` line to `~/.zshrc`.

The CLI only reads the credential from `BUFFER_API_KEY`. Your existing file already uses that name. Either export it into the current shell:

```sh
set -a
source /Users/ian/src/personal/writing/snacks/.env
set +a
```

or point the CLI at the file without copying the secret:

```sh
buffer --env-file /Users/ian/src/personal/writing/snacks/.env account
```

An already-exported environment variable takes precedence over the env file.

## Quick tour

Output is human-readable in a terminal and JSON automatically when piped. Use `--json` or `--output json` when a script or agent should always receive JSON.

```sh
buffer account
buffer organizations list
buffer channels list
buffer channels list --json | jq '.[] | {id, service, displayName}'

buffer posts list --status scheduled
buffer posts list --status scheduled,sent --all --json
buffer posts get --id POST_ID --json
```

When there is exactly one Buffer organization, its ID is inferred. Otherwise add `--organization-id ID` to list commands.

### Schedule posts

Add to the next queue slot:

```sh
buffer posts create \
  --channel-id CHANNEL_ID \
  --text 'Hello from Rust' \
  --mode addToQueue
```

Schedule for an exact time (a timezone is required and normalized to UTC):

```sh
buffer posts create \
  --channel-id CHANNEL_ID \
  --text 'Ten o’clock in New York' \
  --at '2026-08-01T10:00:00-04:00'
```

Other modes are `shareNow` and `shareNext`. Add `--draft` to save a draft. `--scheduling-type automatic` is the default; notification publishing is also supported.

Always inspect a mutation first when automating:

```sh
buffer posts create --channel-id CHANNEL_ID --text 'Check me' --dry-run --json
```

`--dry-run` never constructs an API client, so it works without a key.

### JSON and stdin input

The complete Buffer `CreatePostInput` or `EditPostInput` can come from JSON. This is the route for threads, service-specific metadata, and advanced assets:

```sh
buffer posts create --input post.json --json

printf '%s' '{
  "channelId": "CHANNEL_ID",
  "schedulingType": "automatic",
  "mode": "addToQueue",
  "text": "Hello"
}' | buffer posts create --input - --dry-run --json
```

Flags and repeatable `--set FIELD=VALUE` values override JSON input. Dotted paths build nested objects:

```sh
buffer posts create \
  --channel-id CHANNEL_ID \
  --text 'A post with a first comment' \
  --set metadata.linkedin.firstComment='A first comment' \
  --dry-run --json
```

`--image-url` and `--video-url` create the new array-based asset input Buffer began enforcing in May/June 2026. Media must already be available at a public URL; Buffer has no upload endpoint.

### Manage posts

```sh
buffer posts edit --id POST_ID --text 'Revised text'
buffer posts edit --id POST_ID --at '2026-08-02T09:30:00-04:00'
buffer posts move --id POST_ID --position top

buffer posts delete --id POST_ID --dry-run --json
buffer posts delete --id POST_ID --yes
```

Queue moving is currently marked experimental by Buffer. Deletion requires `--yes`; the CLI never prompts, which keeps it deterministic for agents and scripts.

## Agent and script support

```sh
buffer schema --json
buffer schema                 # embedded agent guide in human mode
buffer completion zsh
```

JSON errors go to stderr. Exit codes are `0` success, `2` usage/validation, `3` API error, `4` authentication error, and `1` for other failures. Raw GraphQL queries are available through `buffer graphql`; raw mutations additionally require `--allow-mutation`.

See [docs/agent-guide.md](docs/agent-guide.md) for the compact process and safety contract.

## Development

```sh
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test
```

The implementation targets Buffer's live GraphQL schema as inspected on July 18, 2026. Buffer's API is evolving quickly, so the raw GraphQL command provides immediate access to new read operations while wrapped commands are updated deliberately.
