use std::time::Duration;

use reqwest::{StatusCode, Url};
use serde::Serialize;
use serde_json::Value;

use crate::error::{AppError, Result};

pub struct ApiClient {
    client: reqwest::Client,
    endpoint: Url,
    api_key: String,
}

#[derive(Serialize)]
struct GraphqlRequest<'a> {
    query: &'a str,
    variables: &'a Value,
}

impl ApiClient {
    pub fn from_env(endpoint: &str, timeout_seconds: u64) -> Result<Self> {
        let api_key = std::env::var("BUFFER_API_KEY").map_err(|_| {
            AppError::Auth(
                "BUFFER_API_KEY is not set; export it or pass --env-file /path/to/.env".to_owned(),
            )
        })?;
        if api_key.trim().is_empty() {
            return Err(AppError::Auth("BUFFER_API_KEY is empty".to_owned()));
        }
        let api_key = api_key.trim().to_owned();

        let endpoint = Url::parse(endpoint)
            .map_err(|error| AppError::Usage(format!("invalid --api-url: {error}")))?;
        let local_endpoint = endpoint
            .host_str()
            .is_some_and(|host| matches!(host, "localhost" | "127.0.0.1" | "::1"));
        if endpoint.scheme() != "https" && !local_endpoint {
            return Err(AppError::Usage(
                "--api-url must use HTTPS unless it targets localhost".to_owned(),
            ));
        }
        let mut builder = reqwest::Client::builder()
            .user_agent(concat!("buffer-rust-cli/", env!("CARGO_PKG_VERSION")));
        if timeout_seconds != 0 {
            builder = builder.timeout(Duration::from_secs(timeout_seconds));
        }
        let client = builder
            .build()
            .map_err(|error| AppError::Other(error.into()))?;

        Ok(Self {
            client,
            endpoint,
            api_key,
        })
    }

    pub async fn execute(&self, query: &str, variables: &Value) -> Result<Value> {
        let response = self
            .client
            .post(self.endpoint.clone())
            .bearer_auth(&self.api_key)
            .json(&GraphqlRequest { query, variables })
            .send()
            .await
            .map_err(|error| AppError::Api(format!("Buffer request failed: {error}")))?;
        let status = response.status();
        let body = response
            .text()
            .await
            .map_err(|error| AppError::Api(format!("could not read Buffer response: {error}")))?;
        let envelope: Value = match serde_json::from_str(&body) {
            Ok(envelope) => envelope,
            Err(_error)
                if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN =>
            {
                return Err(AppError::Auth(format!(
                    "Buffer rejected the API key (HTTP {status})"
                )));
            }
            Err(error) => {
                let summary = truncate_for_error(&body, 300);
                return Err(AppError::Api(format!(
                    "Buffer returned HTTP {status} with invalid JSON: {error}; body: {summary}"
                )));
            }
        };

        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(AppError::Auth(format_api_errors(&envelope).unwrap_or_else(
                || format!("Buffer rejected the API key (HTTP {status})"),
            )));
        }
        if !status.is_success() {
            return Err(AppError::Api(
                format_api_errors(&envelope)
                    .unwrap_or_else(|| format!("Buffer returned HTTP {status}")),
            ));
        }
        if let Some(message) = format_api_errors(&envelope) {
            return Err(AppError::Api(message));
        }

        envelope
            .get("data")
            .cloned()
            .ok_or_else(|| AppError::Api("Buffer response did not contain data".to_owned()))
    }
}

fn format_api_errors(envelope: &Value) -> Option<String> {
    let errors = envelope.get("errors")?.as_array()?;
    if errors.is_empty() {
        return None;
    }
    let messages = errors
        .iter()
        .filter_map(|error| error.get("message").and_then(Value::as_str))
        .collect::<Vec<_>>();
    if messages.is_empty() {
        Some("Buffer returned an unspecified GraphQL error".to_owned())
    } else {
        Some(messages.join("; "))
    }
}

fn truncate_for_error(value: &str, max_chars: usize) -> String {
    let mut chars = value.chars();
    let prefix = chars.by_ref().take(max_chars).collect::<String>();
    if chars.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
}
