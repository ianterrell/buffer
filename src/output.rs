use std::fmt::{self, Write as _};
use std::io::{self, IsTerminal, Write as _};

use serde::Serialize;
use serde_json::{Value, json};

use crate::cli::OutputFormat;
use crate::error::{AppError, Result};

#[derive(Debug, Clone, Copy)]
pub struct Output {
    json: bool,
}

impl Output {
    pub fn from_cli(format: OutputFormat, json_flag: bool) -> Self {
        let json = json_flag
            || match format {
                OutputFormat::Auto => !io::stdout().is_terminal(),
                OutputFormat::Human => false,
                OutputFormat::Json => true,
            };
        Self { json }
    }

    pub const fn is_json(self) -> bool {
        self.json
    }

    pub fn value<T: Serialize + ?Sized>(value: &T) -> Result<()> {
        let mut rendered =
            serde_json::to_string_pretty(value).map_err(|error| AppError::Other(error.into()))?;
        rendered.push('\n');
        Self::write(&rendered)
    }

    pub fn text(text: &str) -> Result<()> {
        Self::write(text)
    }

    pub fn account(self, account: &Value) -> Result<()> {
        if self.json {
            return Self::value(account);
        }
        let mut rendered = String::new();
        push_field(&mut rendered, "Name", string(account, "name"));
        push_field(&mut rendered, "Email", string(account, "email"));
        push_field(&mut rendered, "Timezone", string(account, "timezone"));
        push_field(&mut rendered, "Account ID", string(account, "id"));
        rendered.push_str("\nOrganizations\n");
        let organizations = account
            .get("organizations")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        rendered.push_str(&organizations_table(organizations));
        Self::write(&rendered)
    }

    pub fn organizations(self, organizations: &[Value]) -> Result<()> {
        if self.json {
            return Self::value(organizations);
        }
        Self::write(&organizations_table(organizations))
    }

    pub fn channels(self, channels: &[Value]) -> Result<()> {
        if self.json {
            return Self::value(channels);
        }
        if channels.is_empty() {
            return Self::write("No channels.\n");
        }
        let rows = channels
            .iter()
            .map(|channel| {
                let state = if boolean(channel, "isDisconnected") {
                    "disconnected"
                } else if boolean(channel, "isQueuePaused") {
                    "paused"
                } else {
                    "ready"
                };
                vec![
                    string(channel, "service"),
                    preferred_name(channel),
                    state.to_owned(),
                    string(channel, "timezone"),
                    string(channel, "id"),
                ]
            })
            .collect::<Vec<_>>();
        Self::write(&table(
            &["SERVICE", "NAME", "STATE", "TIMEZONE", "ID"],
            &rows,
        ))
    }

    pub fn channel(self, channel: &Value) -> Result<()> {
        if self.json {
            return Self::value(channel);
        }
        let mut rendered = String::new();
        push_field(&mut rendered, "Name", preferred_name(channel));
        push_field(&mut rendered, "Service", string(channel, "service"));
        push_field(&mut rendered, "Type", string(channel, "type"));
        push_field(&mut rendered, "Timezone", string(channel, "timezone"));
        push_field(&mut rendered, "Channel ID", string(channel, "id"));
        push_field(
            &mut rendered,
            "Organization ID",
            string(channel, "organizationId"),
        );
        let state = if boolean(channel, "isDisconnected") {
            "disconnected"
        } else if boolean(channel, "isQueuePaused") {
            "paused"
        } else {
            "ready"
        };
        push_field(&mut rendered, "State", state.to_owned());

        rendered.push_str("\nPosting schedule\n");
        let schedule = channel
            .get("postingSchedule")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        if schedule.is_empty() {
            rendered.push_str("  No schedule.\n");
        } else {
            for day in schedule {
                let times = day
                    .get("times")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ");
                let paused = if boolean(day, "paused") {
                    " (paused)"
                } else {
                    ""
                };
                let _ = writeln!(
                    rendered,
                    "  {:<3}  {}{}",
                    string(day, "day"),
                    if times.is_empty() { "—" } else { &times },
                    paused
                );
            }
        }
        Self::write(&rendered)
    }

    pub fn posts(self, result: &Value) -> Result<()> {
        if self.json {
            return Self::value(result);
        }
        let posts = result
            .get("items")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        if posts.is_empty() {
            return Self::write("No posts.\n");
        }
        let rows = posts
            .iter()
            .map(|post| {
                vec![
                    timestamp_or_dash(post, "dueAt"),
                    string(post, "status"),
                    string(post, "channelService"),
                    truncate(&single_line(&string(post, "text")), 56),
                    string(post, "id"),
                ]
            })
            .collect::<Vec<_>>();
        let mut rendered = table(&["DUE", "STATUS", "SERVICE", "TEXT", "ID"], &rows);
        let count = result.get("count").and_then(Value::as_u64).unwrap_or(0);
        let has_next = result
            .pointer("/pageInfo/hasNextPage")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let _ = writeln!(
            rendered,
            "{count} post(s){}",
            if has_next { "; more available" } else { "" }
        );
        if has_next
            && let Some(cursor) = result
                .pointer("/pageInfo/endCursor")
                .and_then(Value::as_str)
        {
            let _ = writeln!(rendered, "Next cursor: {cursor}");
        }
        Self::write(&rendered)
    }

    pub fn post(self, post: &Value, verb: Option<&str>) -> Result<()> {
        if self.json {
            return Self::value(post);
        }
        let mut rendered = String::new();
        if let Some(verb) = verb {
            let _ = writeln!(rendered, "{verb} post {}\n", string(post, "id"));
        }
        push_field(&mut rendered, "Status", string(post, "status"));
        push_field(
            &mut rendered,
            "Channel",
            format!(
                "{} ({})",
                string(post, "channelService"),
                string(post, "channelId")
            ),
        );
        push_field(&mut rendered, "Due", timestamp_or_dash(post, "dueAt"));
        push_field(&mut rendered, "Sent", timestamp_or_dash(post, "sentAt"));
        push_field(&mut rendered, "Mode", string(post, "shareMode"));
        push_field(&mut rendered, "Publishing", string(post, "schedulingType"));
        push_field(&mut rendered, "Post ID", string(post, "id"));
        if let Some(link) = post.get("externalLink").and_then(Value::as_str) {
            push_field(&mut rendered, "External link", link.to_owned());
        }
        rendered.push_str("\nText\n");
        let text = string(post, "text");
        if text.is_empty() {
            rendered.push_str("  (empty)\n");
        } else {
            for line in text.lines() {
                rendered.push_str("  ");
                rendered.push_str(line);
                rendered.push('\n');
            }
        }

        if let Some(assets) = post.get("assets").and_then(Value::as_array)
            && !assets.is_empty()
        {
            rendered.push_str("\nAssets\n");
            for asset in assets {
                let _ = writeln!(
                    rendered,
                    "  {}  {}",
                    string(asset, "type"),
                    string(asset, "source")
                );
            }
        }
        if let Some(error) = post.get("error").filter(|value| !value.is_null()) {
            rendered.push_str("\nPublishing error\n  ");
            rendered.push_str(&string(error, "message"));
            rendered.push('\n');
        }
        if let Some(metrics) = post.get("metrics").and_then(Value::as_array) {
            rendered.push_str("\nMetrics\n");
            for metric in metrics {
                let _ = writeln!(
                    rendered,
                    "  {:<24} {} {}",
                    string(metric, "name"),
                    metric
                        .get("value")
                        .map_or_else(String::new, Value::to_string),
                    string(metric, "unit")
                );
            }
        }
        Self::write(&rendered)
    }

    pub fn deleted(self, id: &str) -> Result<()> {
        if self.json {
            Self::value(&json!({"deleted": true, "id": id}))
        } else {
            Self::write(&format!("Deleted post {id}\n"))
        }
    }

    pub fn dry_run(self, operation: &str, input: &Value) -> Result<()> {
        let value = json!({"dryRun": true, "operation": operation, "input": input});
        if self.json {
            Self::value(&value)
        } else {
            let rendered = serde_json::to_string_pretty(&value)
                .map_err(|error| AppError::Other(error.into()))?;
            Self::write(&format!("Dry run; no request sent.\n{rendered}\n"))
        }
    }

    pub fn print_error(self, error: &AppError) {
        let rendered = if self.json {
            serde_json::to_string(&json!({
                "error": {"kind": error.kind(), "message": error.to_string()}
            }))
            .unwrap_or_else(|_| format!("error: {error}"))
        } else {
            format!("error: {error}")
        };
        let _ = writeln!(io::stderr().lock(), "{rendered}");
    }

    fn write(text: &str) -> Result<()> {
        let mut stdout = io::stdout().lock();
        stdout.write_all(text.as_bytes())?;
        stdout.flush()?;
        Ok(())
    }
}

fn organizations_table(organizations: &[Value]) -> String {
    if organizations.is_empty() {
        return "No organizations.\n".to_owned();
    }
    let rows = organizations
        .iter()
        .map(|organization| {
            vec![
                string(organization, "name"),
                organization
                    .get("channelCount")
                    .map_or_else(String::new, Value::to_string),
                string(organization, "id"),
            ]
        })
        .collect::<Vec<_>>();
    table(&["NAME", "CHANNELS", "ID"], &rows)
}

fn table(headers: &[&str], rows: &[Vec<String>]) -> String {
    let mut widths = headers
        .iter()
        .map(|header| header.len())
        .collect::<Vec<_>>();
    for row in rows {
        for (index, cell) in row.iter().enumerate().take(widths.len()) {
            widths[index] = widths[index].max(cell.chars().count());
        }
    }
    let mut rendered = String::new();
    push_row(
        &mut rendered,
        &headers.iter().map(ToString::to_string).collect::<Vec<_>>(),
        &widths,
    );
    push_row(
        &mut rendered,
        &widths
            .iter()
            .map(|width| "-".repeat(*width))
            .collect::<Vec<_>>(),
        &widths,
    );
    for row in rows {
        push_row(&mut rendered, row, &widths);
    }
    rendered
}

fn push_row(rendered: &mut String, cells: &[String], widths: &[usize]) {
    for (index, width) in widths.iter().enumerate() {
        if index != 0 {
            rendered.push_str("  ");
        }
        let cell = cells.get(index).map_or("", String::as_str);
        rendered.push_str(cell);
        let padding = width.saturating_sub(cell.chars().count());
        rendered.push_str(&" ".repeat(padding));
    }
    rendered.push('\n');
}

fn push_field(rendered: &mut String, label: &str, value: impl fmt::Display) {
    let _ = writeln!(rendered, "{label:<16} {value}");
}

fn preferred_name(value: &Value) -> String {
    value
        .get("displayName")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .or_else(|| value.get("name").and_then(Value::as_str))
        .unwrap_or_default()
        .to_owned()
}

fn string(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn boolean(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn timestamp_or_dash(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("—")
        .to_owned()
}

fn single_line(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate(value: &str, max_chars: usize) -> String {
    let mut chars = value.chars();
    let prefix = chars.by_ref().take(max_chars).collect::<String>();
    if chars.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
}
