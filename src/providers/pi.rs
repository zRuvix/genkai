//! Pi writes one JSONL per session under `~/.pi/agent/sessions/<project>/`.
//! Usage sits on assistant messages, standalone `usage` entries, and compaction / branch summaries.

use std::path::PathBuf;

use serde_json::Value;

use crate::config::{expand_home, push_unique};
use crate::model::{parse_timestamp, token_count, Provider, Speed, Totals, UsageRecord};

pub fn data_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(dir) = std::env::var("PI_CODING_AGENT_SESSION_DIR") {
        if !dir.trim().is_empty() {
            push_unique(&mut out, expand_home(&dir));
        }
    }
    let agent = match std::env::var("PI_CODING_AGENT_DIR") {
        Ok(d) if !d.trim().is_empty() => Some(expand_home(&d)),
        _ => dirs::home_dir().map(|h| h.join(".pi").join("agent")),
    };
    if let Some(agent) = agent {
        push_unique(&mut out, agent.join("sessions"));
    }
    out
}

pub fn parse_file(path: &std::path::Path) -> Vec<UsageRecord> {
    let mut session = String::new();
    let mut out = Vec::new();
    super::for_each_marked_line(path, &[b"\"usage\"", b"\"session\""], |line| {
        let Ok(v) = serde_json::from_slice::<Value>(line) else {
            return;
        };
        let kind = v.get("type").and_then(Value::as_str).unwrap_or("");
        if kind == "session" {
            if let Some(id) = v.get("id").and_then(Value::as_str) {
                session = id.to_string();
            }
            return;
        }
        let Some(id) = v.get("id").and_then(Value::as_str) else {
            return;
        };
        let Some(ts_raw) = v.get("timestamp").and_then(Value::as_str) else {
            return;
        };
        let Some(timestamp) = parse_timestamp(v.get("timestamp")) else {
            return;
        };
        let source = match kind {
            "message" => match v.get("message") {
                Some(m)
                    if matches!(
                        m.get("role").and_then(Value::as_str),
                        Some("assistant") | Some("toolResult")
                    ) =>
                {
                    m
                }
                _ => return,
            },
            "usage" | "compaction" | "branch_summary" => &v,
            _ => return,
        };
        let Some(usage) = source.get("usage").filter(|u| u.is_object()) else {
            return;
        };
        let provider = source.get("provider").and_then(Value::as_str);
        let rate_model = source
            .get("responseModel")
            .and_then(Value::as_str)
            .or_else(|| source.get("model").and_then(Value::as_str));
        let model = match (provider, rate_model) {
            (Some(p), Some(m)) => format!("{p}/{m}"),
            _ => "Tools/summaries".to_string(),
        };
        let output = token_count(usage.get("output"));
        let totals = Totals {
            // Pi's input and cache counters are already disjoint.
            input: token_count(usage.get("input")),
            cache_read: token_count(usage.get("cacheRead")),
            cache_write: token_count(usage.get("cacheWrite")),
            output,
            reasoning: token_count(usage.get("reasoning")).min(output),
        };
        let cost = usage
            .pointer("/cost/total")
            .and_then(Value::as_f64)
            .filter(|c| c.is_finite() && *c > 0.0);
        if totals.total() == 0 && cost.is_none() {
            return;
        }
        out.push(UsageRecord {
            provider: Provider::Pi,
            timestamp,
            dedupe_key: Some(format!("pi:{id}:{ts_raw}:{model}")),
            model,
            session_id: session.clone(),
            project: None,
            totals,
            cache_write_1h: 0,
            reported_cost: cost,
            speed: Speed::Standard,
        });
    });
    out
}
