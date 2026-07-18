use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};
use serde::Serialize;

pub const DEFAULT_API_URL: &str = "https://api.buffer.com";

#[derive(Debug, Parser)]
#[command(
    name = "buffer",
    version,
    about = "Read, schedule, and manage Buffer posts",
    long_about = "A human- and agent-friendly CLI for Buffer's current GraphQL API.\n\nCredentials are read from BUFFER_API_KEY. Output is human-readable on a terminal and JSON when piped."
)]
pub struct Cli {
    /// Output format. Auto uses human output on a terminal and JSON when piped.
    #[arg(long, global = true, value_enum, default_value_t = OutputFormat::Auto)]
    pub output: OutputFormat,

    /// Always emit machine-readable JSON (shorthand for --output json).
    #[arg(long, global = true)]
    pub json: bool,

    /// Load environment variables from this file without overriding existing variables.
    #[arg(long, global = true, value_name = "PATH")]
    pub env_file: Option<PathBuf>,

    /// Buffer GraphQL endpoint. Primarily useful for testing.
    #[arg(
        long,
        global = true,
        env = "BUFFER_API_URL",
        default_value = DEFAULT_API_URL,
        hide_env_values = true
    )]
    pub api_url: String,

    /// HTTP timeout in seconds; 0 disables the timeout.
    #[arg(long, global = true, default_value_t = 30)]
    pub timeout: u64,

    /// Validate and print mutations without sending them.
    #[arg(long, global = true)]
    pub dry_run: bool,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Clone, Copy, Default, ValueEnum)]
pub enum OutputFormat {
    #[default]
    Auto,
    Human,
    Json,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Show the authenticated account and its organizations.
    Account,
    /// Read organizations (Buffer workspaces).
    #[command(alias = "orgs")]
    Organizations {
        #[command(subcommand)]
        command: OrganizationsCommand,
    },
    /// Read connected social channels.
    Channels {
        #[command(subcommand)]
        command: ChannelsCommand,
    },
    /// Read, schedule, edit, move, and delete posts.
    Posts {
        #[command(subcommand)]
        command: PostsCommand,
    },
    /// Send a raw GraphQL document for API features not wrapped yet.
    Graphql(GraphqlArgs),
    /// Describe this CLI's stable command and JSON contracts.
    Schema,
    /// Generate shell completion code on stdout.
    Completion {
        #[arg(value_enum)]
        shell: CompletionShell,
    },
}

#[derive(Debug, Subcommand)]
pub enum OrganizationsCommand {
    /// List organizations available to the API key.
    List,
}

#[derive(Debug, Subcommand)]
pub enum ChannelsCommand {
    /// List channels for an organization.
    List {
        /// Organization ID. Inferred when the account has exactly one organization.
        #[arg(long)]
        organization_id: Option<String>,
    },
    /// Get one channel, including its posting schedule.
    Get {
        #[arg(long)]
        id: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum PostsCommand {
    /// List and filter posts with cursor pagination.
    List(PostListArgs),
    /// Get one post.
    Get {
        #[arg(long)]
        id: String,
        /// Include experimental normalized metrics.
        #[arg(long)]
        metrics: bool,
    },
    /// Create a queued, scheduled, immediate, next, or draft post.
    Create(PostCreateArgs),
    /// Edit an existing post. Missing scheduling fields are read from the post.
    Edit(PostEditArgs),
    /// Delete a post. Requires --yes unless --dry-run is set.
    Delete {
        #[arg(long)]
        id: String,
        /// Confirm deletion without an interactive prompt.
        #[arg(long)]
        yes: bool,
    },
    /// Move a queued post to the top or bottom (experimental Buffer API).
    Move {
        #[arg(long)]
        id: String,
        #[arg(long, value_enum)]
        position: QueuePosition,
    },
}

#[derive(Debug, Args)]
pub struct PostListArgs {
    /// Organization ID. Inferred when the account has exactly one organization.
    #[arg(long)]
    pub organization_id: Option<String>,

    /// Filter by channel ID. Repeat or use comma-separated IDs.
    #[arg(long, value_delimiter = ',')]
    pub channel_id: Vec<String>,

    /// Filter by status. Repeat or use comma-separated statuses.
    #[arg(long, value_enum, value_delimiter = ',')]
    pub status: Vec<PostStatus>,

    /// Include posts due at or after this RFC 3339 timestamp.
    #[arg(long)]
    pub due_after: Option<String>,

    /// Include posts due at or before this RFC 3339 timestamp.
    #[arg(long)]
    pub due_before: Option<String>,

    /// Include posts created at or after this RFC 3339 timestamp.
    #[arg(long)]
    pub created_after: Option<String>,

    /// Include posts created at or before this RFC 3339 timestamp.
    #[arg(long)]
    pub created_before: Option<String>,

    /// Page size.
    #[arg(long, default_value_t = 20, value_parser = clap::value_parser!(u32).range(1..=100))]
    pub first: u32,

    /// Opaque cursor returned by a prior request.
    #[arg(long)]
    pub after: Option<String>,

    /// Follow cursors until every matching post has been fetched.
    #[arg(long)]
    pub all: bool,

    #[arg(long, value_enum, default_value_t = PostSortField::DueAt)]
    pub sort_by: PostSortField,

    #[arg(long, value_enum, default_value_t = SortDirection::Asc)]
    pub direction: SortDirection,
}

#[derive(Debug, Args)]
pub struct PostCreateArgs {
    /// Complete CreatePostInput JSON from a file, or - for stdin.
    #[arg(long, conflicts_with = "input_json")]
    pub input: Option<PathBuf>,

    /// Complete CreatePostInput as an inline JSON object.
    #[arg(long, conflicts_with = "input")]
    pub input_json: Option<String>,

    /// Target channel ID. Overrides input JSON.
    #[arg(long)]
    pub channel_id: Option<String>,

    #[command(flatten)]
    pub post: PostMutationArgs,
}

#[derive(Debug, Args)]
pub struct PostEditArgs {
    /// Complete EditPostInput JSON from a file, or - for stdin.
    #[arg(long, conflicts_with = "input_json")]
    pub input: Option<PathBuf>,

    /// Complete EditPostInput as an inline JSON object.
    #[arg(long, conflicts_with = "input")]
    pub input_json: Option<String>,

    /// Post ID. Overrides input JSON.
    #[arg(long)]
    pub id: Option<String>,

    #[command(flatten)]
    pub post: PostMutationArgs,

    /// Remove every existing asset.
    #[arg(long, conflicts_with_all = ["image_url", "video_url"])]
    pub clear_assets: bool,
}

#[derive(Debug, Args)]
pub struct PostMutationArgs {
    /// Post text. Overrides input JSON.
    #[arg(long, conflicts_with = "text_file")]
    pub text: Option<String>,

    /// Read post text from a UTF-8 file, or - for stdin.
    #[arg(long, value_name = "PATH", conflicts_with = "text")]
    pub text_file: Option<PathBuf>,

    /// Queue mode. --at automatically selects customScheduled.
    #[arg(long, value_enum)]
    pub mode: Option<ShareMode>,

    /// Exact publication time in RFC 3339 format (for example 2026-08-01T14:00:00-04:00).
    #[arg(long)]
    pub at: Option<String>,

    /// Automatic or notification publishing.
    #[arg(long, value_enum)]
    pub scheduling_type: Option<SchedulingType>,

    /// Save the post as a draft.
    #[arg(long)]
    pub draft: bool,

    /// Mark the post as AI-assisted.
    #[arg(long)]
    pub ai_assisted: bool,

    /// Attach an image hosted at a public URL. Repeat for multiple images.
    #[arg(long)]
    pub image_url: Vec<String>,

    /// Attach a video hosted at a public URL. Repeat for multiple videos.
    #[arg(long)]
    pub video_url: Vec<String>,

    /// Replace tag IDs. Repeat or use comma-separated IDs.
    #[arg(long, value_delimiter = ',')]
    pub tag_id: Vec<String>,

    /// Set or replace an input field. Values decode as JSON; dotted paths are supported.
    #[arg(long = "set", value_name = "FIELD=VALUE")]
    pub sets: Vec<String>,
}

#[derive(Debug, Args)]
pub struct GraphqlArgs {
    /// Inline GraphQL query or mutation.
    #[arg(long, conflicts_with = "file", required_unless_present = "file")]
    pub query: Option<String>,

    /// Read a GraphQL document from a file, or - for stdin.
    #[arg(long, conflicts_with = "query", required_unless_present = "query")]
    pub file: Option<PathBuf>,

    /// Inline JSON variables object.
    #[arg(long, conflicts_with = "variables_file")]
    pub variables: Option<String>,

    /// Read a JSON variables object from a file, or - for stdin.
    #[arg(long, conflicts_with = "variables")]
    pub variables_file: Option<PathBuf>,

    /// Permit a raw GraphQL mutation. Raw operations are read-only by default.
    #[arg(long)]
    pub allow_mutation: bool,
}

#[derive(Debug, Clone, Copy, ValueEnum, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PostStatus {
    Draft,
    #[value(name = "needs_approval", alias = "needs-approval")]
    NeedsApproval,
    Scheduled,
    Sending,
    Sent,
    Error,
}

impl PostStatus {
    pub const fn api_value(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::NeedsApproval => "needs_approval",
            Self::Scheduled => "scheduled",
            Self::Sending => "sending",
            Self::Sent => "sent",
            Self::Error => "error",
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum PostSortField {
    DueAt,
    CreatedAt,
}

impl PostSortField {
    pub const fn api_value(self) -> &'static str {
        match self {
            Self::DueAt => "dueAt",
            Self::CreatedAt => "createdAt",
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum SortDirection {
    Asc,
    Desc,
}

impl SortDirection {
    pub const fn api_value(self) -> &'static str {
        match self {
            Self::Asc => "asc",
            Self::Desc => "desc",
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum SchedulingType {
    Automatic,
    Notification,
}

impl SchedulingType {
    pub const fn api_value(self) -> &'static str {
        match self {
            Self::Automatic => "automatic",
            Self::Notification => "notification",
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum ShareMode {
    #[value(name = "addToQueue", alias = "queue", alias = "add-to-queue")]
    AddToQueue,
    #[value(name = "shareNow", alias = "now", alias = "share-now")]
    ShareNow,
    #[value(name = "shareNext", alias = "next", alias = "share-next")]
    ShareNext,
    #[value(
        name = "customScheduled",
        alias = "scheduled",
        alias = "custom-scheduled"
    )]
    CustomScheduled,
}

impl ShareMode {
    pub const fn api_value(self) -> &'static str {
        match self {
            Self::AddToQueue => "addToQueue",
            Self::ShareNow => "shareNow",
            Self::ShareNext => "shareNext",
            Self::CustomScheduled => "customScheduled",
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum QueuePosition {
    Top,
    Bottom,
}

impl QueuePosition {
    pub const fn api_value(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Bottom => "bottom",
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CompletionShell {
    Bash,
    Elvish,
    Fish,
    #[value(name = "powershell", alias = "power-shell")]
    PowerShell,
    Zsh,
}

impl From<CompletionShell> for clap_complete::Shell {
    fn from(value: CompletionShell) -> Self {
        match value {
            CompletionShell::Bash => Self::Bash,
            CompletionShell::Elvish => Self::Elvish,
            CompletionShell::Fish => Self::Fish,
            CompletionShell::PowerShell => Self::PowerShell,
            CompletionShell::Zsh => Self::Zsh,
        }
    }
}
