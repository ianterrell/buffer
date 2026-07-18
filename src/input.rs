use std::fs;
use std::io::{self, Read};
use std::path::Path;

use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Map, Value};

use crate::error::{AppError, Result};

pub fn read_json_object(path: Option<&Path>, inline: Option<&str>) -> Result<Map<String, Value>> {
    read_json_object_with_mode(path, inline, true)
}

pub fn read_json_object_exact(
    path: Option<&Path>,
    inline: Option<&str>,
) -> Result<Map<String, Value>> {
    read_json_object_with_mode(path, inline, false)
}

fn read_json_object_with_mode(
    path: Option<&Path>,
    inline: Option<&str>,
    unwrap_input: bool,
) -> Result<Map<String, Value>> {
    let Some(contents) = read_optional(path, inline)? else {
        return Ok(Map::new());
    };
    let value: Value = serde_json::from_str(&contents)
        .map_err(|error| AppError::Usage(format!("input must be valid JSON: {error}")))?;
    let object = value
        .as_object()
        .ok_or_else(|| AppError::Usage("input must be a JSON object".to_owned()))?;
    if unwrap_input
        && object.len() == 1
        && let Some(input) = object.get("input").and_then(Value::as_object)
    {
        return Ok(input.clone());
    }
    Ok(object.clone())
}

pub fn read_text(path: &Path) -> Result<String> {
    if path == Path::new("-") {
        let mut contents = String::new();
        io::stdin().read_to_string(&mut contents)?;
        Ok(contents)
    } else {
        fs::read_to_string(path)
            .map_err(|error| AppError::Usage(format!("could not read {}: {error}", path.display())))
    }
}

pub fn apply_sets(object: &mut Map<String, Value>, sets: &[String]) -> Result<()> {
    for assignment in sets {
        let (path, raw_value) = assignment.split_once('=').ok_or_else(|| {
            AppError::Usage(format!(
                "invalid --set {assignment:?}; expected FIELD=VALUE"
            ))
        })?;
        if path.is_empty() || path.split('.').any(str::is_empty) {
            return Err(AppError::Usage(format!(
                "invalid --set path {path:?}; path components must not be empty"
            )));
        }
        let value =
            serde_json::from_str(raw_value).unwrap_or_else(|_| Value::String(raw_value.to_owned()));
        set_dotted(object, path, value)?;
    }
    Ok(())
}

pub fn normalize_timestamp(raw: &str, flag: &str) -> Result<String> {
    let parsed = DateTime::parse_from_rfc3339(raw).map_err(|error| {
        AppError::Usage(format!(
            "{flag} must be an RFC 3339 timestamp with a timezone: {error}"
        ))
    })?;
    Ok(parsed
        .with_timezone(&Utc)
        .to_rfc3339_opts(SecondsFormat::Millis, true))
}

pub fn contains_graphql_mutation(document: &str) -> bool {
    let mut in_string = false;
    let mut in_block_string = false;
    let mut in_comment = false;
    let chars = document.chars().collect::<Vec<_>>();
    let mut token = String::new();
    let mut index = 0;

    while index < chars.len() {
        let character = chars[index];
        if in_comment {
            if character == '\n' {
                in_comment = false;
            }
            index += 1;
            continue;
        }
        if in_block_string {
            if chars.get(index..index + 3) == Some(&['"', '"', '"']) {
                in_block_string = false;
                index += 3;
            } else {
                index += 1;
            }
            continue;
        }
        if in_string {
            if character == '\\' {
                index += 2;
            } else {
                if character == '"' {
                    in_string = false;
                }
                index += 1;
            }
            continue;
        }
        if chars.get(index..index + 3) == Some(&['"', '"', '"']) {
            in_block_string = true;
            index += 3;
            continue;
        }
        if character == '"' {
            in_string = true;
            index += 1;
            continue;
        }
        if character == '#' {
            in_comment = true;
            index += 1;
            continue;
        }
        if character.is_ascii_alphanumeric() || character == '_' {
            token.push(character);
        } else if !token.is_empty() {
            if token == "mutation" {
                return true;
            }
            token.clear();
        }
        index += 1;
    }
    token == "mutation"
}

fn read_optional(path: Option<&Path>, inline: Option<&str>) -> Result<Option<String>> {
    if let Some(path) = path {
        Ok(Some(read_text(path)?))
    } else {
        Ok(inline.map(ToOwned::to_owned))
    }
}

fn set_dotted(object: &mut Map<String, Value>, path: &str, value: Value) -> Result<()> {
    let components = path.split('.').collect::<Vec<_>>();
    let (last, parents) = components
        .split_last()
        .ok_or_else(|| AppError::Usage("--set field must not be empty".to_owned()))?;
    let mut current = object;
    for component in parents {
        let entry = current
            .entry((*component).to_owned())
            .or_insert_with(|| Value::Object(Map::new()));
        current = entry.as_object_mut().ok_or_else(|| {
            AppError::Usage(format!(
                "cannot set {path:?}: {component:?} is not a JSON object"
            ))
        })?;
    }
    current.insert((*last).to_owned(), value);
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn dotted_sets_create_nested_objects_and_decode_json() {
        let mut object = Map::new();
        apply_sets(
            &mut object,
            &[
                "metadata.linkedin.firstComment=Hello".to_owned(),
                "assets=[]".to_owned(),
                "aiAssisted=true".to_owned(),
            ],
        )
        .unwrap();
        assert_eq!(
            Value::Object(object),
            json!({
                "metadata": {"linkedin": {"firstComment": "Hello"}},
                "assets": [],
                "aiAssisted": true
            })
        );
    }

    #[test]
    fn timestamps_are_normalized_to_utc() {
        assert_eq!(
            normalize_timestamp("2026-08-01T10:00:00-04:00", "--at").unwrap(),
            "2026-08-01T14:00:00.000Z"
        );
    }

    #[test]
    fn mutation_detection_ignores_comments_and_strings() {
        assert!(!contains_graphql_mutation(
            "# mutation Nope\nquery { field(arg: \"mutation\") }"
        ));
        assert!(contains_graphql_mutation(
            "fragment A on Post { id } mutation DoIt { thing }"
        ));
    }

    #[test]
    fn exact_json_objects_preserve_graphql_input_variables() {
        let inline = r#"{"input":{"id":"post-1"}}"#;
        assert_eq!(
            Value::Object(read_json_object(None, Some(inline)).unwrap()),
            json!({"id": "post-1"})
        );
        assert_eq!(
            Value::Object(read_json_object_exact(None, Some(inline)).unwrap()),
            json!({"input": {"id": "post-1"}})
        );
    }
}
