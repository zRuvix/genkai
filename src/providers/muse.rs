//! Muse Code records runtime events as JSONL under `<data home>/muse/sessions/`.
//! `model_completed` and `automated_review_completed` events carry token usage.

use std::path::PathBuf;

use chrono::{TimeZone, Utc};
use serde_json::Value;

use crate::config::{expand_home, push_unique};
use crate::model::{token_count, Provider, Speed, Totals, UsageRecord};

pub fn data_dirs() -> Vec<PathBuf> {
    let data = match std::env::var("XDG_DATA_HOME") {
        Ok(d) if !d.trim().is_empty() => expand_home(&d),
        _ => match dirs::home_dir() {
            Some(h) => h.join(".local").join("share"),
            None => return vec![],
        },
    };
    let mut out = Vec::new();
    push_unique(&mut out, data.join("muse").join("sessions"));
    out
}

pub fn parse_file(path: &std::path::Path) -> Vec<UsageRecord> {
    let mut out = Vec::new();
    super::for_each_marked_line(
        path,
        &[b"\"model_completed\"", b"\"automated_review_completed\""],
        |line| {
            let Ok(v) = serde_json::from_slice::<Value>(line) else {
                return;
            };
            if v.get("payload_type").and_then(Value::as_str) != Some("runtime.session") {
                return;
            }
            let Some(event) = v.pointer("/payload/event") else {
                return;
            };
            if !matches!(
                event.get("kind").and_then(Value::as_str),
                Some("model_completed") | Some("automated_review_completed")
            ) {
                return;
            }
            let model = match event.get("model") {
                Some(Value::String(s)) => s.clone(),
                Some(m) => match m.get("model_id").and_then(Value::as_str) {
                    Some(s) => s.to_string(),
                    None => return,
                },
                None => return,
            };
            let Some(usage) = event.get("usage") else {
                return;
            };
            // recorded_at is in microseconds.
            let Some(timestamp) = v
                .get("recorded_at")
                .and_then(Value::as_i64)
                .and_then(|us| Utc.timestamp_millis_opt(us / 1000).single())
            else {
                return;
            };
            let input = token_count(usage.get("input_tokens"));
            let cached = token_count(
                usage
                    .get("cache_read_tokens")
                    .or_else(|| usage.get("cached_input_tokens"))
                    .or_else(|| usage.get("cached_tokens")),
            )
            .min(input);
            let write = token_count(usage.get("cache_write_tokens")).min(input - cached);
            let output = token_count(usage.get("output_tokens"));
            let totals = Totals {
                input: input - cached - write,
                cache_read: cached,
                cache_write: write,
                output,
                reasoning: token_count(usage.get("reasoning_tokens")).min(output),
            };
            if totals.total() == 0 {
                return;
            }
            let id = v
                .pointer("/payload/source_run_record_id")
                .and_then(Value::as_str)
                .or_else(|| v.get("id").and_then(Value::as_str))
                .unwrap_or("");
            out.push(UsageRecord {
                provider: Provider::Muse,
                timestamp,
                model,
                session_id: v
                    .pointer("/stream/id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                project: None,
                totals,
                cache_write_1h: 0,
                reported_cost: None,
                speed: Speed::Standard,
                dedupe_key: (!id.is_empty()).then(|| format!("muse:{id}")),
            });
        },
    );
    out
}
