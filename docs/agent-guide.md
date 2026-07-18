# Buffer CLI agent guide

`buffer` wraps Buffer's current GraphQL API with deterministic commands and JSON I/O.

## Discovery

```sh
buffer --help
buffer posts --help
buffer posts create --help
buffer schema --json
```

The API key is read from `BUFFER_API_KEY`. Never print it, put it in command arguments, or include it in generated files. Use `--env-file /path/to/.env` when the parent process has not exported it.

## Read operations

```sh
buffer account --json
buffer organizations list --json
buffer channels list --json
buffer channels get --id CHANNEL_ID --json
buffer posts list --status scheduled --all --json
buffer posts get --id POST_ID --json
```

If the account has exactly one organization, `channels list` and `posts list` infer it. Otherwise pass `--organization-id`.

`posts list --json` returns:

```json
{
  "items": [],
  "pageInfo": {
    "startCursor": null,
    "endCursor": null,
    "hasPreviousPage": false,
    "hasNextPage": false
  },
  "count": 0
}
```

Use `--all` to follow every cursor. Without it, pass the returned cursor back with `--after`.

## Mutation safety

Use `--dry-run` first. It validates and prints the exact API input without sending a request.

```sh
buffer posts create \
  --channel-id CHANNEL_ID \
  --text 'Hello' \
  --mode addToQueue \
  --dry-run --json
```

For an exact schedule, provide an RFC 3339 timestamp with a timezone. It is normalized to UTC:

```sh
buffer posts create \
  --channel-id CHANNEL_ID \
  --text 'Scheduled post' \
  --at '2026-08-01T10:00:00-04:00' \
  --dry-run --json
```

Create and edit accept a complete Buffer input object from a file or stdin:

```sh
buffer posts create --input post.json --dry-run --json
printf '%s' '{"channelId":"...","text":"Hello","schedulingType":"automatic","mode":"addToQueue"}' \
  | buffer posts create --input - --dry-run --json
```

Repeat `--set FIELD=VALUE` to overlay fields. Valid JSON retains its type; otherwise the value is a string. Dotted paths work for service metadata:

```sh
buffer posts create \
  --channel-id CHANNEL_ID \
  --text 'Hello LinkedIn' \
  --set metadata.linkedin.firstComment='First comment' \
  --dry-run --json
```

Simple hosted media shortcuts use Buffer's current `AssetInput` shape:

```sh
buffer posts create --channel-id CHANNEL_ID --text 'Photo' \
  --image-url https://example.com/photo.jpg --dry-run --json
```

Buffer fetches media from public URLs; this CLI does not upload files. For detailed media metadata, threads, Pinterest boards, platform-specific fields, and other advanced inputs, use `--input` or `--set`.

Edits fill required `mode` and `schedulingType` from the existing post when omitted. Dry-run cannot make that read, so include them explicitly in edit dry runs.

Deletion is non-interactive and requires an explicit confirmation flag:

```sh
buffer posts delete --id POST_ID --dry-run --json
buffer posts delete --id POST_ID --yes --json
```

Raw GraphQL is an escape hatch for newly added API fields. It is read-only unless `--allow-mutation` is present:

```sh
buffer graphql --query 'query { account { id } }' --json
buffer graphql --file query.graphql --variables-file variables.json --json
```

## Process contract

- stdout contains only the requested result.
- stderr contains errors as `{"error":{"kind":"...","message":"..."}}` in JSON mode.
- Exit `0`: success; `2`: usage/validation; `3`: Buffer/API error; `4`: missing or rejected authentication; `1`: other error.
- JSON output is stable enough for `jq` and agent parsing; GraphQL fields can still evolve upstream.
