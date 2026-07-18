use std::collections::HashSet;
use std::io;
use std::path::Path;

use clap::CommandFactory;
use serde_json::{Map, Value, json};

use crate::api::ApiClient;
use crate::cli::{
    ChannelsCommand, Cli, Command, GraphqlArgs, OrganizationsCommand, PostCreateArgs, PostEditArgs,
    PostListArgs, PostMutationArgs, PostsCommand,
};
use crate::error::{AppError, Result};
use crate::input::{
    apply_sets, contains_graphql_mutation, normalize_timestamp, read_json_object,
    read_json_object_exact, read_text,
};
use crate::output::Output;
use crate::queries;

pub async fn run(cli: Cli, output: &Output) -> Result<()> {
    let Cli {
        output: _,
        json: _,
        env_file,
        api_url,
        timeout,
        dry_run,
        command,
    } = cli;
    if let Some(path) = &env_file {
        dotenvy::from_path(path).map_err(|_| {
            AppError::Usage(format!(
                "could not load environment file {} (the file is unreadable or invalid)",
                path.display()
            ))
        })?;
    }
    let runtime = Runtime {
        api_url,
        timeout,
        dry_run,
    };

    match command {
        Command::Schema => print_schema(*output),
        Command::Completion { shell } => {
            let mut command = Cli::command();
            let shell: clap_complete::Shell = shell.into();
            clap_complete::generate(shell, &mut command, "buffer", &mut io::stdout());
            Ok(())
        }
        Command::Account => {
            let client = client(&runtime)?;
            account(&client, *output).await
        }
        Command::Organizations { command } => {
            let client = client(&runtime)?;
            match command {
                OrganizationsCommand::List => organizations(&client, *output).await,
            }
        }
        Command::Channels { command } => {
            let client = client(&runtime)?;
            match command {
                ChannelsCommand::List { organization_id } => {
                    channels(&client, organization_id, *output).await
                }
                ChannelsCommand::Get { id } => channel(&client, &id, *output).await,
            }
        }
        Command::Posts { command } => match command {
            PostsCommand::Create(args) => create_post(&runtime, args, *output).await,
            PostsCommand::Edit(args) => edit_post(&runtime, args, *output).await,
            PostsCommand::Delete { id, yes } => delete_post(&runtime, &id, yes, *output).await,
            PostsCommand::Move { id, position } => {
                move_post(&runtime, &id, position.api_value(), *output).await
            }
            PostsCommand::List(args) => {
                let client = client(&runtime)?;
                list_posts(&client, args, *output).await
            }
            PostsCommand::Get { id, metrics } => {
                let client = client(&runtime)?;
                let post = fetch_post(&client, &id, metrics).await?;
                output.post(&post, None)
            }
        },
        Command::Graphql(args) => raw_graphql(&runtime, args, *output).await,
    }
}

struct Runtime {
    api_url: String,
    timeout: u64,
    dry_run: bool,
}

fn client(runtime: &Runtime) -> Result<ApiClient> {
    ApiClient::from_env(&runtime.api_url, runtime.timeout)
}

async fn account(client: &ApiClient, output: Output) -> Result<()> {
    let data = client.execute(queries::ACCOUNT, &json!({})).await?;
    let account = required_field(&data, "account")?;
    output.account(account)
}

async fn organizations(client: &ApiClient, output: Output) -> Result<()> {
    let organizations = fetch_organizations(client).await?;
    output.organizations(&organizations)
}

async fn channels(
    client: &ApiClient,
    organization_id: Option<String>,
    output: Output,
) -> Result<()> {
    let organization_id = resolve_organization(client, organization_id).await?;
    let data = client
        .execute(
            queries::CHANNELS,
            &json!({"input": {"organizationId": organization_id}}),
        )
        .await?;
    let channels = required_field(&data, "channels")?
        .as_array()
        .ok_or_else(|| AppError::Api("Buffer returned invalid channels data".to_owned()))?;
    output.channels(channels)
}

async fn channel(client: &ApiClient, id: &str, output: Output) -> Result<()> {
    require_nonempty(id, "--id")?;
    let data = client
        .execute(queries::CHANNEL, &json!({"input": {"id": id}}))
        .await?;
    output.channel(required_field(&data, "channel")?)
}

async fn list_posts(client: &ApiClient, args: PostListArgs, output: Output) -> Result<()> {
    let organization_id = resolve_organization(client, args.organization_id.clone()).await?;
    let input = build_posts_input(&organization_id, &args)?;
    let mut after = args.after;
    let mut items = Vec::new();
    let mut seen_cursors = HashSet::new();
    let final_page_info;

    loop {
        let data = client
            .execute(
                queries::POSTS,
                &json!({"input": input, "first": args.first, "after": after}),
            )
            .await?;
        let posts = required_field(&data, "posts")?;
        let edges = posts
            .get("edges")
            .and_then(Value::as_array)
            .ok_or_else(|| AppError::Api("Buffer returned invalid post edges".to_owned()))?;
        items.extend(edges.iter().filter_map(|edge| edge.get("node")).cloned());
        let page_info = posts
            .get("pageInfo")
            .cloned()
            .ok_or_else(|| AppError::Api("Buffer returned no pagination data".to_owned()))?;
        let has_next = page_info
            .get("hasNextPage")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if !args.all || !has_next {
            final_page_info = page_info;
            break;
        }
        let cursor = page_info
            .get("endCursor")
            .and_then(Value::as_str)
            .filter(|cursor| !cursor.is_empty())
            .ok_or_else(|| {
                AppError::Api("Buffer reported another page without an end cursor".to_owned())
            })?
            .to_owned();
        if !seen_cursors.insert(cursor.clone()) {
            return Err(AppError::Api(
                "Buffer repeated a pagination cursor; stopping to avoid a loop".to_owned(),
            ));
        }
        after = Some(cursor);
    }

    let result = json!({
        "items": items,
        "pageInfo": final_page_info,
        "count": items.len(),
    });
    output.posts(&result)
}

async fn create_post(runtime: &Runtime, args: PostCreateArgs, output: Output) -> Result<()> {
    let input = build_create_input(args)?;
    validate_post_input(&input, true)?;
    let input_value = Value::Object(input);
    if runtime.dry_run {
        return output.dry_run("createPost", &input_value);
    }
    let client = client(runtime)?;
    let data = client
        .execute(queries::CREATE_POST, &json!({"input": input_value}))
        .await?;
    let post = mutation_post(&data, "createPost")?;
    output.post(post, Some("Created"))
}

async fn edit_post(runtime: &Runtime, args: PostEditArgs, output: Output) -> Result<()> {
    let mut input = build_edit_input(args)?;
    let id = required_string(&input, "id", "--id or input.id is required")?.to_owned();

    if runtime.dry_run {
        validate_post_input(&input, false)?;
        return output.dry_run("editPost", &Value::Object(input));
    }

    let client = client(runtime)?;
    let mode_was_missing = !input.contains_key("mode");
    if !input.contains_key("schedulingType") || mode_was_missing {
        let existing = fetch_post(&client, &id, false).await?;
        if !input.contains_key("schedulingType") {
            let scheduling_type = existing
                .get("schedulingType")
                .and_then(Value::as_str)
                .unwrap_or("automatic");
            input.insert(
                "schedulingType".to_owned(),
                Value::String(scheduling_type.to_owned()),
            );
        }
        if !input.contains_key("mode") {
            let mode = existing
                .get("shareMode")
                .and_then(Value::as_str)
                .ok_or_else(|| AppError::Api("post has no share mode".to_owned()))?;
            input.insert("mode".to_owned(), Value::String(mode.to_owned()));
        }
        if input.get("mode").and_then(Value::as_str) == Some("customScheduled")
            && !input.contains_key("dueAt")
            && let Some(due_at) = existing.get("dueAt").and_then(Value::as_str)
        {
            input.insert("dueAt".to_owned(), Value::String(due_at.to_owned()));
        }
        if mode_was_missing
            && !input.contains_key("saveToDraft")
            && existing.get("status").and_then(Value::as_str) == Some("draft")
        {
            input.insert("saveToDraft".to_owned(), Value::Bool(true));
        }
    }
    validate_post_input(&input, false)?;
    let data = client
        .execute(queries::EDIT_POST, &json!({"input": Value::Object(input)}))
        .await?;
    let post = mutation_post(&data, "editPost")?;
    output.post(post, Some("Edited"))
}

async fn delete_post(runtime: &Runtime, id: &str, yes: bool, output: Output) -> Result<()> {
    require_nonempty(id, "--id")?;
    let input = json!({"id": id});
    if runtime.dry_run {
        return output.dry_run("deletePost", &input);
    }
    if !yes {
        return Err(AppError::Usage(
            "deletion requires --yes (or use --dry-run to inspect it)".to_owned(),
        ));
    }
    let client = client(runtime)?;
    let data = client
        .execute(queries::DELETE_POST, &json!({"input": input}))
        .await?;
    let payload = mutation_success(&data, "deletePost", "DeletePostSuccess")?;
    let deleted_id = payload.get("id").and_then(Value::as_str).unwrap_or(id);
    output.deleted(deleted_id)
}

async fn move_post(runtime: &Runtime, id: &str, position: &str, output: Output) -> Result<()> {
    require_nonempty(id, "--id")?;
    let input = json!({"id": id, "position": position});
    if runtime.dry_run {
        return output.dry_run("movePostInQueue", &input);
    }
    let client = client(runtime)?;
    let data = client
        .execute(queries::MOVE_POST, &json!({"input": input}))
        .await?;
    let post = mutation_post(&data, "movePostInQueue")?;
    output.post(post, Some("Moved"))
}

async fn raw_graphql(runtime: &Runtime, args: GraphqlArgs, output: Output) -> Result<()> {
    if args.file.as_deref() == Some(Path::new("-"))
        && args.variables_file.as_deref() == Some(Path::new("-"))
    {
        return Err(AppError::Usage(
            "--file - and --variables-file - cannot both read stdin".to_owned(),
        ));
    }
    let document = if let Some(query) = args.query {
        query
    } else {
        read_text(
            args.file
                .as_deref()
                .ok_or_else(|| AppError::Usage("--query or --file is required".to_owned()))?,
        )?
    };
    if document.trim().is_empty() {
        return Err(AppError::Usage("GraphQL document is empty".to_owned()));
    }
    if contains_graphql_mutation(&document) && !args.allow_mutation {
        return Err(AppError::Usage(
            "raw GraphQL mutations require --allow-mutation".to_owned(),
        ));
    }
    let variables =
        read_json_object_exact(args.variables_file.as_deref(), args.variables.as_deref())?;
    let variables = Value::Object(variables);
    if runtime.dry_run {
        return output.dry_run(
            "graphql",
            &json!({"query": document, "variables": variables}),
        );
    }
    let client = client(runtime)?;
    let data = client.execute(&document, &variables).await?;
    Output::value(&data)
}

async fn fetch_organizations(client: &ApiClient) -> Result<Vec<Value>> {
    let data = client.execute(queries::ACCOUNT, &json!({})).await?;
    let organizations = required_field(required_field(&data, "account")?, "organizations")?
        .as_array()
        .ok_or_else(|| AppError::Api("Buffer returned invalid organizations data".to_owned()))?;
    Ok(organizations.clone())
}

async fn resolve_organization(client: &ApiClient, provided: Option<String>) -> Result<String> {
    if let Some(id) = provided {
        require_nonempty(&id, "--organization-id")?;
        return Ok(id);
    }
    let organizations = fetch_organizations(client).await?;
    match organizations.as_slice() {
        [] => Err(AppError::Usage(
            "the authenticated account has no organizations".to_owned(),
        )),
        [organization] => required_string(
            organization
                .as_object()
                .ok_or_else(|| AppError::Api("invalid organization data".to_owned()))?,
            "id",
            "organization has no ID",
        )
        .map(ToOwned::to_owned),
        many => {
            let choices = many
                .iter()
                .map(|organization| {
                    format!(
                        "{} ({})",
                        organization
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("unnamed"),
                        organization
                            .get("id")
                            .and_then(Value::as_str)
                            .unwrap_or("unknown")
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            Err(AppError::Usage(format!(
                "multiple organizations are available; pass --organization-id. Choices: {choices}"
            )))
        }
    }
}

async fn fetch_post(client: &ApiClient, id: &str, metrics: bool) -> Result<Value> {
    require_nonempty(id, "--id")?;
    let query = if metrics {
        queries::POST_WITH_METRICS
    } else {
        queries::POST
    };
    let data = client.execute(query, &json!({"input": {"id": id}})).await?;
    required_field(&data, "post").cloned()
}

fn build_posts_input(organization_id: &str, args: &PostListArgs) -> Result<Value> {
    let mut filters = Map::new();
    if !args.channel_id.is_empty() {
        for id in &args.channel_id {
            require_nonempty(id, "--channel-id")?;
        }
        filters.insert("channelIds".to_owned(), json!(args.channel_id));
    }
    if !args.status.is_empty() {
        filters.insert(
            "status".to_owned(),
            Value::Array(
                args.status
                    .iter()
                    .map(|status| Value::String(status.api_value().to_owned()))
                    .collect(),
            ),
        );
    }
    insert_date_filter(
        &mut filters,
        "dueAt",
        args.due_after.as_deref(),
        args.due_before.as_deref(),
    )?;
    insert_date_filter(
        &mut filters,
        "createdAt",
        args.created_after.as_deref(),
        args.created_before.as_deref(),
    )?;

    let mut input = Map::new();
    input.insert(
        "organizationId".to_owned(),
        Value::String(organization_id.to_owned()),
    );
    if !filters.is_empty() {
        input.insert("filter".to_owned(), Value::Object(filters));
    }
    input.insert(
        "sort".to_owned(),
        json!([{
            "field": args.sort_by.api_value(),
            "direction": args.direction.api_value()
        }]),
    );
    Ok(Value::Object(input))
}

fn build_create_input(args: PostCreateArgs) -> Result<Map<String, Value>> {
    if args.input.as_deref() == Some(Path::new("-"))
        && args.post.text_file.as_deref() == Some(Path::new("-"))
    {
        return Err(AppError::Usage(
            "--input - and --text-file - cannot both read stdin".to_owned(),
        ));
    }
    let mut input = read_json_object(args.input.as_deref(), args.input_json.as_deref())?;
    if let Some(channel_id) = args.channel_id {
        input.insert("channelId".to_owned(), Value::String(channel_id));
    }
    apply_post_args(&mut input, args.post, false)?;
    input
        .entry("schedulingType".to_owned())
        .or_insert_with(|| Value::String("automatic".to_owned()));
    input
        .entry("mode".to_owned())
        .or_insert_with(|| Value::String("addToQueue".to_owned()));
    Ok(input)
}

fn build_edit_input(args: PostEditArgs) -> Result<Map<String, Value>> {
    if args.input.as_deref() == Some(Path::new("-"))
        && args.post.text_file.as_deref() == Some(Path::new("-"))
    {
        return Err(AppError::Usage(
            "--input - and --text-file - cannot both read stdin".to_owned(),
        ));
    }
    let mut input = read_json_object(args.input.as_deref(), args.input_json.as_deref())?;
    if let Some(id) = args.id {
        input.insert("id".to_owned(), Value::String(id));
    }
    apply_post_args(&mut input, args.post, true)?;
    if args.clear_assets {
        input.insert("assets".to_owned(), json!([]));
    }
    Ok(input)
}

fn apply_post_args(
    input: &mut Map<String, Value>,
    args: PostMutationArgs,
    editing: bool,
) -> Result<()> {
    apply_sets(input, &args.sets)?;
    if let Some(text) = args.text {
        input.insert("text".to_owned(), Value::String(text));
    } else if let Some(path) = args.text_file {
        input.insert("text".to_owned(), Value::String(read_text(&path)?));
    }
    if let Some(scheduling_type) = args.scheduling_type {
        input.insert(
            "schedulingType".to_owned(),
            Value::String(scheduling_type.api_value().to_owned()),
        );
    }
    if let Some(mode) = args.mode {
        input.insert(
            "mode".to_owned(),
            Value::String(mode.api_value().to_owned()),
        );
    }
    if let Some(at) = args.at {
        if input
            .get("mode")
            .and_then(Value::as_str)
            .is_some_and(|mode| mode != "customScheduled")
        {
            return Err(AppError::Usage(
                "--at conflicts with a mode other than customScheduled".to_owned(),
            ));
        }
        input.insert(
            "dueAt".to_owned(),
            Value::String(normalize_timestamp(&at, "--at")?),
        );
        input.insert(
            "mode".to_owned(),
            Value::String("customScheduled".to_owned()),
        );
    }
    if args.draft {
        input.insert("saveToDraft".to_owned(), Value::Bool(true));
    }
    if args.ai_assisted {
        input.insert("aiAssisted".to_owned(), Value::Bool(true));
    }
    if !args.tag_id.is_empty() {
        input.insert("tagIds".to_owned(), json!(args.tag_id));
    }
    if !args.image_url.is_empty() || !args.video_url.is_empty() {
        let mut assets = Vec::new();
        for url in args.image_url {
            require_nonempty(&url, "--image-url")?;
            assets.push(json!({"image": {"url": url}}));
        }
        for url in args.video_url {
            require_nonempty(&url, "--video-url")?;
            assets.push(json!({"video": {"url": url}}));
        }
        input.insert("assets".to_owned(), Value::Array(assets));
    } else if !editing {
        input
            .entry("assets".to_owned())
            .or_insert_with(|| json!([]));
    }
    Ok(())
}

fn validate_post_input(input: &Map<String, Value>, creating: bool) -> Result<()> {
    if creating {
        required_string(
            input,
            "channelId",
            "--channel-id or input.channelId is required",
        )?;
    } else {
        required_string(input, "id", "--id or input.id is required")?;
    }
    let scheduling_type = required_string(
        input,
        "schedulingType",
        "schedulingType is required (use --scheduling-type)",
    )?;
    if !matches!(scheduling_type, "automatic" | "notification") {
        return Err(AppError::Usage(format!(
            "invalid schedulingType {scheduling_type:?}; expected automatic or notification"
        )));
    }
    let mode = required_string(input, "mode", "mode is required (use --mode)")?;
    if !matches!(
        mode,
        "addToQueue" | "shareNow" | "shareNext" | "customScheduled"
    ) {
        return Err(AppError::Usage(format!(
            "invalid mode {mode:?}; expected addToQueue, shareNow, shareNext, or customScheduled"
        )));
    }
    if mode == "customScheduled" {
        let due_at = required_string(
            input,
            "dueAt",
            "customScheduled mode requires dueAt (use --at)",
        )?;
        normalize_timestamp(due_at, "dueAt")?;
    }
    if let Some(assets) = input.get("assets")
        && !assets.is_array()
    {
        return Err(AppError::Usage("assets must be a JSON array".to_owned()));
    }
    Ok(())
}

fn insert_date_filter(
    filters: &mut Map<String, Value>,
    field: &str,
    start: Option<&str>,
    end: Option<&str>,
) -> Result<()> {
    let mut comparator = Map::new();
    if let Some(start) = start {
        comparator.insert(
            "start".to_owned(),
            Value::String(normalize_timestamp(start, &format!("--{field}-after"))?),
        );
    }
    if let Some(end) = end {
        comparator.insert(
            "end".to_owned(),
            Value::String(normalize_timestamp(end, &format!("--{field}-before"))?),
        );
    }
    if !comparator.is_empty() {
        filters.insert(field.to_owned(), Value::Object(comparator));
    }
    Ok(())
}

fn mutation_post<'a>(data: &'a Value, field: &str) -> Result<&'a Value> {
    let payload = mutation_success(data, field, "PostActionSuccess")?;
    payload
        .get("post")
        .ok_or_else(|| AppError::Api(format!("{field} succeeded without returning a post")))
}

fn mutation_success<'a>(data: &'a Value, field: &str, success_type: &str) -> Result<&'a Value> {
    let payload = required_field(data, field)?;
    let typename = payload
        .get("__typename")
        .and_then(Value::as_str)
        .unwrap_or("UnknownError");
    if typename == success_type {
        return Ok(payload);
    }
    let message = payload
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("Buffer rejected the mutation");
    Err(AppError::Api(format!("{typename}: {message}")))
}

fn required_field<'a>(value: &'a Value, field: &str) -> Result<&'a Value> {
    value
        .get(field)
        .filter(|value| !value.is_null())
        .ok_or_else(|| AppError::Api(format!("Buffer response did not contain {field}")))
}

fn required_string<'a>(
    object: &'a Map<String, Value>,
    field: &str,
    message: &str,
) -> Result<&'a str> {
    object
        .get(field)
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| AppError::Usage(message.to_owned()))
}

fn require_nonempty(value: &str, flag: &str) -> Result<()> {
    if value.trim().is_empty() {
        Err(AppError::Usage(format!("{flag} must not be empty")))
    } else {
        Ok(())
    }
}

fn print_schema(output: Output) -> Result<()> {
    let schema = json!({
        "schemaVersion": 1,
        "cliVersion": env!("CARGO_PKG_VERSION"),
        "authentication": {"environmentVariable": "BUFFER_API_KEY", "envFileFlag": "--env-file"},
        "output": {
            "default": "auto (human on a TTY, JSON when piped)",
            "jsonFlags": ["--json", "--output json"],
            "errors": {"stream": "stderr", "shape": {"error": {"kind": "string", "message": "string"}}}
        },
        "commands": [
            {"command": "account", "json": "Account object"},
            {"command": "organizations list", "json": "Organization[]"},
            {"command": "channels list", "json": "Channel[]"},
            {"command": "channels get --id ID", "json": "Channel object"},
            {"command": "posts list", "json": {"items": "Post[]", "pageInfo": "PageInfo", "count": "number"}},
            {"command": "posts get --id ID", "json": "Post object"},
            {"command": "posts create", "input": "CreatePostInput via flags, --input, --input-json, stdin, or --set", "json": "created Post object"},
            {"command": "posts edit", "input": "EditPostInput via flags, --input, --input-json, stdin, or --set", "json": "edited Post object"},
            {"command": "posts delete --id ID --yes", "json": {"deleted": true, "id": "PostId"}},
            {"command": "posts move --id ID --position top|bottom", "json": "moved Post object", "experimental": true},
            {"command": "graphql", "json": "GraphQL data object", "safety": "mutations require --allow-mutation"}
        ],
        "mutationSafety": {
            "dryRun": "--dry-run validates and prints input without an API request",
            "deleteConfirmation": "posts delete requires --yes",
            "rawMutationConfirmation": "graphql mutations require --allow-mutation"
        }
    });
    if output.is_json() {
        Output::value(&schema)
    } else {
        Output::text(include_str!("../docs/agent-guide.md"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::{PostSortField, SortDirection};

    fn empty_post_args() -> PostMutationArgs {
        PostMutationArgs {
            text: None,
            text_file: None,
            mode: None,
            at: None,
            scheduling_type: None,
            draft: false,
            ai_assisted: false,
            image_url: Vec::new(),
            video_url: Vec::new(),
            tag_id: Vec::new(),
            sets: Vec::new(),
        }
    }

    #[test]
    fn create_flags_build_current_asset_input_shape() {
        let mut post = empty_post_args();
        post.text = Some("Hello".to_owned());
        post.image_url = vec!["https://example.com/image.jpg".to_owned()];
        let input = build_create_input(PostCreateArgs {
            input: None,
            input_json: None,
            channel_id: Some("channel-1".to_owned()),
            post,
        })
        .unwrap();
        assert_eq!(input["schedulingType"], "automatic");
        assert_eq!(input["mode"], "addToQueue");
        assert_eq!(
            input["assets"],
            json!([{"image": {"url": "https://example.com/image.jpg"}}])
        );
    }

    #[test]
    fn post_filters_use_current_comparator_shape() {
        let args = PostListArgs {
            organization_id: None,
            channel_id: vec!["channel-1".to_owned()],
            status: Vec::new(),
            due_after: Some("2026-08-01T10:00:00-04:00".to_owned()),
            due_before: None,
            created_after: None,
            created_before: None,
            first: 20,
            after: None,
            all: false,
            sort_by: PostSortField::DueAt,
            direction: SortDirection::Asc,
        };
        let input = build_posts_input("org-1", &args).unwrap();
        assert_eq!(
            input.pointer("/filter/dueAt/start"),
            Some(&json!("2026-08-01T14:00:00.000Z"))
        );
    }
}
