//! Claude Code writes one JSONL transcript per session under `<claude home>/projects/<project>/`.
//! Each assistant line carries `message.usage`; a message is repeated once per content block,
//! so records are deduplicated by `message.id:requestId` (max of each token channel).

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::config::{expand_home, push_unique, Config};
use crate::model::{parse_timestamp, token_count, Provider, Speed, Totals, UsageRecord};

const SYNTHETIC_MODEL: &str = "<synthetic>";

/// Folders that hold Claude transcripts (`.../projects`).
pub fn data_dirs(cfg: &Config) -> Vec<PathBuf> {
    let mut homes: Vec<PathBuf> = cfg.claude_dirs.iter().map(|d| expand_home(d)).collect();
    if homes.is_empty() {
        if let Ok(env) = std::env::var("CLAUDE_CONFIG_DIR") {
            // Accepts a comma-separated list, like other usage tools do.
            homes.extend(
                env.split(',')
                    .filter(|s| !s.trim().is_empty())
                    .map(expand_home),
            );
        }
    }
    if homes.is_empty() {
        if let Some(home) = dirs::home_dir() {
            homes.push(home.join(".claude"));
            homes.push(home.join(".config").join("claude"));
        }
    }
    let mut out = Vec::new();
    for home in homes {
        let projects = if home.ends_with("projects") {
            home
        } else {
            home.join("projects")
        };
        push_unique(&mut out, projects);
    }
    out
}

pub fn parse_file(path: &Path) -> Vec<UsageRecord> {
    let mut out = Vec::new();
    super::for_each_marked_line(path, &[b"\"usage\""], |line| {
        if let Ok(value) = serde_json::from_slice::<Value>(line) {
            parse_record(&value, &mut out);
        }
    });
    out
}

fn cache_write_1h(usage: &Value) -> u64 {
    token_count(
        usage
            .get("cache_creation")
            .and_then(|c| c.get("ephemeral_1h_input_tokens")),
    )
}

fn totals_of(usage: &Value) -> Totals {
    Totals {
        input: token_count(usage.get("input_tokens")),
        cache_read: token_count(usage.get("cache_read_input_tokens")),
        cache_write: token_count(usage.get("cache_creation_input_tokens")),
        output: token_count(usage.get("output_tokens")),
        // Anthropic folds thinking tokens into output and does not break them out.
        reasoning: 0,
    }
}

fn parse_record(record: &Value, out: &mut Vec<UsageRecord>) {
    if record.get("type").and_then(Value::as_str) != Some("assistant") {
        return;
    }
    let Some(message) = record.get("message").filter(|m| m.is_object()) else {
        return;
    };
    let Some(usage) = message.get("usage").filter(|u| u.is_object()) else {
        return;
    };
    let Some(timestamp) = parse_timestamp(record.get("timestamp")) else {
        return;
    };
    let model = message.get("model").and_then(Value::as_str).unwrap_or("");
    if model.is_empty() || model == SYNTHETIC_MODEL {
        return;
    }

    let message_id = message.get("id").and_then(Value::as_str);
    let request_id = record.get("requestId").and_then(Value::as_str);
    let dedupe_key = (message_id.is_some() || request_id.is_some())
        .then(|| format!("{}:{}", message_id.unwrap_or(""), request_id.unwrap_or("")));

    let session_id = record
        .get("sessionId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let project = record
        .get("cwd")
        .and_then(Value::as_str)
        .map(str::to_string);
    let speed = if usage.get("speed").and_then(Value::as_str) == Some("fast") {
        Speed::Fast
    } else {
        Speed::Standard
    };
    let reported_cost = record
        .get("costUSD")
        .and_then(Value::as_f64)
        .filter(|c| c.is_finite());

    out.push(UsageRecord {
        provider: Provider::Claude,
        timestamp,
        model: model.to_string(),
        session_id: session_id.clone(),
        project: project.clone(),
        totals: totals_of(usage),
        cache_write_1h: cache_write_1h(usage),
        reported_cost,
        speed,
        dedupe_key: dedupe_key.clone(),
    });

    // Advisor calls run on another model and appear only in `iterations`.
    if let Some(iterations) = usage.get("iterations").and_then(Value::as_array) {
        for (index, advisor) in iterations.iter().enumerate() {
            if advisor.get("type").and_then(Value::as_str) != Some("advisor_message") {
                continue;
            }
            let advisor_model = advisor.get("model").and_then(Value::as_str).unwrap_or("");
            if advisor_model.is_empty() || advisor_model == SYNTHETIC_MODEL {
                continue;
            }
            out.push(UsageRecord {
                provider: Provider::Claude,
                timestamp,
                model: advisor_model.to_string(),
                session_id: session_id.clone(),
                project: project.clone(),
                totals: totals_of(advisor),
                cache_write_1h: cache_write_1h(advisor),
                reported_cost: None,
                speed,
                dedupe_key: dedupe_key.as_ref().map(|k| format!("{k}:advisor:{index}")),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_assistant_usage_and_skips_synthetic() {
        let line = r#"{"type":"assistant","timestamp":"2026-01-01T00:00:00Z","sessionId":"s","requestId":"q","cwd":"/a","message":{"id":"m","model":"claude-sonnet-4-5","usage":{"input_tokens":3,"cache_read_input_tokens":100,"cache_creation_input_tokens":20,"output_tokens":7,"cache_creation":{"ephemeral_1h_input_tokens":5}}}}"#;
        let synthetic = r#"{"type":"assistant","timestamp":"2026-01-01T00:00:00Z","message":{"model":"<synthetic>","usage":{"input_tokens":1}}}"#;
        let mut out = Vec::new();
        parse_record(&serde_json::from_str(line).unwrap(), &mut out);
        parse_record(&serde_json::from_str(synthetic).unwrap(), &mut out);
        assert_eq!(out.len(), 1);
        let r = &out[0];
        assert_eq!(
            (
                r.totals.input,
                r.totals.cache_read,
                r.totals.cache_write,
                r.totals.output
            ),
            (3, 100, 20, 7)
        );
        assert_eq!(r.cache_write_1h, 5);
        assert_eq!(r.dedupe_key.as_deref(), Some("m:q"));
    }
}
