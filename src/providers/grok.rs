//! Grok Build writes ACP session updates to `<grok home>/sessions/<project>/<session>/updates.jsonl`.
//! A `turn_completed` update carries the turn's usage, split per model, with the real cost in
//! `costUsdTicks` (1e10 ticks per dollar).

use std::path::PathBuf;

use chrono::{TimeZone, Utc};
use serde_json::Value;

use crate::config::{expand_home, push_unique};
use crate::model::{token_count, Provider, Speed, Totals, UsageRecord};

const TICKS_PER_DOLLAR: f64 = 10_000_000_000.0;

pub fn data_dirs() -> Vec<PathBuf> {
    let home = match std::env::var("GROK_HOME") {
        Ok(h) if !h.trim().is_empty() => expand_home(&h),
        _ => match dirs::home_dir() {
            Some(h) => h.join(".grok"),
            None => return vec![],
        },
    };
    let mut out = Vec::new();
    push_unique(&mut out, home.join("sessions"));
    out
}

struct Counts {
    input: u64,
    output: u64,
    cache_read: u64,
    cache_write: u64,
    reasoning: u64,
    ticks: Option<f64>,
}

fn counts(v: &Value) -> Counts {
    Counts {
        input: token_count(v.get("inputTokens")),
        output: token_count(v.get("outputTokens")),
        cache_read: token_count(v.get("cachedReadTokens")),
        cache_write: token_count(v.get("cacheCreationTokens")),
        reasoning: token_count(v.get("reasoningTokens")),
        ticks: v
            .get("costUsdTicks")
            .and_then(Value::as_f64)
            .filter(|t| t.is_finite() && *t >= 0.0),
    }
}

fn totals(c: &Counts) -> Totals {
    // Grok reports input inclusive of the cached part, like Codex.
    Totals {
        input: c.input.saturating_sub(c.cache_read + c.cache_write),
        cache_read: c.cache_read,
        cache_write: c.cache_write,
        output: c.output,
        reasoning: c.reasoning.min(c.output),
    }
}

pub fn parse_file(path: &std::path::Path) -> Vec<UsageRecord> {
    let mut out = Vec::new();
    super::for_each_marked_line(path, &[b"\"turn_completed\""], |line| {
        if let Ok(v) = serde_json::from_slice::<Value>(line) {
            parse_record(&v, &mut out);
        }
    });
    out
}

fn parse_record(record: &Value, out: &mut Vec<UsageRecord>) {
    let Some(params) = record.get("params") else {
        return;
    };
    let Some(update) = params.get("update") else {
        return;
    };
    if update.get("sessionUpdate").and_then(Value::as_str) != Some("turn_completed") {
        return;
    }
    let Some(usage) = update.get("usage").filter(|u| u.is_object()) else {
        return;
    };
    let session = params
        .get("sessionId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let prompt = update.get("prompt_id").and_then(Value::as_str);
    let ms = params
        .pointer("/_meta/agentTimestampMs")
        .and_then(Value::as_f64)
        .or_else(|| {
            record.get("timestamp").and_then(Value::as_f64).map(|t| {
                if t > 1e12 {
                    t
                } else {
                    t * 1000.0
                }
            })
        });
    let Some(timestamp) = ms.and_then(|ms| Utc.timestamp_millis_opt(ms as i64).single()) else {
        return;
    };

    let top = counts(usage);
    let models: Vec<(String, Counts)> = usage
        .get("modelUsage")
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .filter(|(k, _)| !k.is_empty())
                .map(|(k, v)| (k.clone(), counts(v)))
                .collect()
        })
        .unwrap_or_default();

    let record_for = |model: &str, t: Totals, cost: Option<f64>| UsageRecord {
        provider: Provider::Grok,
        timestamp,
        model: model.to_string(),
        session_id: session.clone(),
        project: None,
        totals: t,
        cache_write_1h: 0,
        reported_cost: cost,
        speed: Speed::Standard,
        dedupe_key: prompt.map(|p| {
            format!(
                "grok:{session}:{p}:{}:{model}",
                timestamp.timestamp_millis()
            )
        }),
    };

    if models.is_empty() {
        let t = totals(&top);
        if t.total() > 0 {
            out.push(record_for(
                "grok",
                t,
                top.ticks.map(|x| x / TICKS_PER_DOLLAR),
            ));
        }
        return;
    }
    // Models without their own cost share what is left of the turn's cost by tokens.
    let ticked: f64 = models.iter().filter_map(|(_, c)| c.ticks).sum::<f64>() / TICKS_PER_DOLLAR;
    let unticked_tokens: u64 = models
        .iter()
        .filter(|(_, c)| c.ticks.is_none())
        .map(|(_, c)| totals(c).total())
        .sum();
    let remaining = top.ticks.map(|t| (t / TICKS_PER_DOLLAR - ticked).max(0.0));
    for (model, c) in &models {
        let t = totals(c);
        if t.total() == 0 {
            continue;
        }
        let cost = c
            .ticks
            .map(|x| x / TICKS_PER_DOLLAR)
            .or_else(|| match remaining {
                Some(r) if unticked_tokens > 0 => {
                    Some(r * t.total() as f64 / unticked_tokens as f64)
                }
                _ => None,
            });
        out.push(record_for(model, t, cost));
    }
}
