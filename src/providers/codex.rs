//! Codex writes rollouts to `<codex home>/sessions/YYYY/MM/DD/rollout-*.jsonl`.
//! `token_count` events carry no model, so the model is carried forward from the latest
//! `turn_context`, and the service tier from `thread_settings_applied`.
//! `token_usage_record` lines with a `response_id` are an authoritative per-request ledger;
//! when present, context snapshots (`token_count`) are only used as a baseline.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde_json::Value;

use crate::config::{expand_home, push_unique, Config};
use crate::model::{parse_timestamp, Provider, Speed, Totals, UsageRecord};

/// Codex homes (each holds `sessions/` and maybe `archived_sessions/`).
pub fn homes(cfg: &Config) -> Vec<PathBuf> {
    let mut homes: Vec<PathBuf> = cfg.codex_dirs.iter().map(|d| expand_home(d)).collect();
    if homes.is_empty() {
        if let Ok(env) = std::env::var("CODEX_HOME") {
            if !env.trim().is_empty() {
                homes.push(expand_home(&env));
            }
        }
    }
    if homes.is_empty() {
        if let Some(home) = dirs::home_dir() {
            homes.push(home.join(".codex"));
        }
    }
    homes
}

pub fn data_dirs(cfg: &Config) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for home in homes(cfg) {
        push_unique(&mut out, home.join("sessions"));
        push_unique(&mut out, home.join("archived_sessions"));
    }
    out
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Usage {
    input: u64,
    cached: u64,
    cache_write: u64,
    output: u64,
    reasoning: u64,
    total: u64,
}

impl Usage {
    fn read(value: Option<&Value>) -> Option<Usage> {
        let v = value?.as_object()?;
        let num = |key: &str| -> Option<u64> {
            match v.get(key) {
                None | Some(Value::Null) => Some(0),
                Some(n) => n
                    .as_f64()
                    .filter(|n| n.is_finite() && *n >= 0.0)
                    .map(|n| n as u64),
            }
        };
        let input = v.get("input_tokens")?.as_f64()? as u64;
        let output = v.get("output_tokens")?.as_f64()? as u64;
        let usage = Usage {
            input,
            cached: num("cached_input_tokens")?,
            cache_write: num("cache_write_input_tokens")?,
            output,
            reasoning: num("reasoning_output_tokens")?,
            total: match v.get("total_tokens") {
                None | Some(Value::Null) => input + output,
                Some(n) => n.as_f64()? as u64,
            },
        };
        let valid = usage.cached + usage.cache_write <= usage.input
            && usage.reasoning <= usage.output
            && usage.total >= usage.input + usage.output;
        valid.then_some(usage)
    }

    fn plus(self, o: Usage) -> Usage {
        Usage {
            input: self.input + o.input,
            cached: self.cached + o.cached,
            cache_write: self.cache_write + o.cache_write,
            output: self.output + o.output,
            reasoning: self.reasoning + o.reasoning,
            total: self.total + o.total,
        }
    }

    fn minus(self, o: Usage) -> Option<Usage> {
        Some(Usage {
            input: self.input.checked_sub(o.input)?,
            cached: self.cached.checked_sub(o.cached)?,
            cache_write: self.cache_write.checked_sub(o.cache_write)?,
            output: self.output.checked_sub(o.output)?,
            reasoning: self.reasoning.checked_sub(o.reasoning)?,
            total: self.total.checked_sub(o.total)?,
        })
    }

    fn is_empty_request(self) -> bool {
        self.input + self.output == 0
    }
}

struct Pending {
    timestamp: DateTime<Utc>,
    model: String,
    speed: Speed,
    usage: Usage,
}

#[derive(Default)]
struct State {
    model: String,
    speed: Speed,
    session_id: String,
    cwd: Option<String>,
    saw_meta: bool,
    last_cumulative: Option<Usage>,
    last_signature: Option<Usage>,
    ledger_active: bool,
    pending: Vec<Pending>,
    suppress_fork_copies: bool,
    fork_anchor: Option<DateTime<Utc>>,
}

/// Forks copy parent history in a burst (ms gaps); real child usage follows a model turn.
const FORK_COPY_MAX_GAP_MS: i64 = 1000;

impl State {
    fn is_fork_copy(&mut self, ts: DateTime<Utc>) -> bool {
        if !self.suppress_fork_copies {
            return false;
        }
        if let Some(anchor) = self.fork_anchor {
            if (ts - anchor).num_milliseconds() < FORK_COPY_MAX_GAP_MS {
                self.fork_anchor = Some(ts);
                return true;
            }
        }
        self.suppress_fork_copies = false;
        self.last_signature = None;
        false
    }

    fn record(
        &self,
        usage: Usage,
        ts: DateTime<Utc>,
        model: &str,
        speed: Speed,
        key: String,
    ) -> UsageRecord {
        UsageRecord {
            provider: Provider::Codex,
            timestamp: ts,
            model: model.to_string(),
            session_id: self.session_id.clone(),
            project: self.cwd.clone(),
            totals: Totals {
                // Codex reports `input_tokens` inclusive of the cached portion.
                input: usage.input - usage.cached - usage.cache_write,
                cache_read: usage.cached,
                cache_write: usage.cache_write,
                output: usage.output,
                reasoning: usage.reasoning,
            },
            cache_write_1h: 0,
            reported_cost: None,
            speed,
            dedupe_key: Some(key),
        }
    }

    /// Key used to drop the same request seen in two files (a rollout moved to the archive).
    fn snapshot_key(&self, ts: DateTime<Utc>, u: Usage) -> String {
        format!(
            "codex:{}:{}:{}:{}:{}:{}",
            self.session_id,
            ts.timestamp_millis(),
            u.input,
            u.cached,
            u.output,
            u.reasoning
        )
    }
}

fn is_forked_meta(payload: &Value) -> bool {
    payload
        .get("forked_from_id")
        .and_then(Value::as_str)
        .is_some()
        || payload
            .pointer("/source/subagent/thread_spawn/parent_thread_id")
            .and_then(Value::as_str)
            .is_some()
}

fn speed_of(tier: Option<&Value>) -> Speed {
    match tier.and_then(Value::as_str) {
        Some("priority") | Some("fast") => Speed::Fast,
        Some("ultrafast") => Speed::Ultrafast,
        _ => Speed::Standard,
    }
}

pub fn parse_file(path: &Path) -> Vec<UsageRecord> {
    let mut state = State::default();
    let mut out = Vec::new();
    let markers: &[&[u8]] = &[
        b"\"token_count\"",
        b"\"token_usage_record\"",
        b"\"turn_context\"",
        b"\"thread_settings_applied\"",
        b"\"session_meta\"",
    ];
    super::for_each_marked_line(path, markers, |line| {
        if let Ok(value) = serde_json::from_slice::<Value>(line) {
            parse_line(&value, &mut state, &mut out);
        }
    });
    out
}

fn parse_line(record: &Value, state: &mut State, out: &mut Vec<UsageRecord>) {
    let Some(payload) = record.get("payload").filter(|p| p.is_object()) else {
        return;
    };
    let kind = record.get("type").and_then(Value::as_str).unwrap_or("");
    let payload_type = payload.get("type").and_then(Value::as_str).unwrap_or("");

    match kind {
        "session_meta" => {
            // Only the first meta identifies this session; later ones are copied ancestors.
            if state.saw_meta {
                return;
            }
            state.saw_meta = true;
            if let Some(id) = payload
                .get("id")
                .or_else(|| payload.get("session_id"))
                .and_then(Value::as_str)
            {
                state.session_id = id.to_string();
            }
            state.cwd = payload
                .get("cwd")
                .and_then(Value::as_str)
                .map(str::to_string);
            if let Some(ts) = parse_timestamp(record.get("timestamp")) {
                if is_forked_meta(payload) {
                    state.suppress_fork_copies = true;
                    state.fork_anchor = Some(ts);
                }
            }
            return;
        }
        "turn_context" => {
            state.ledger_active = false;
            if let Some(model) = payload.get("model").and_then(Value::as_str) {
                state.model = model.to_string();
            }
            return;
        }
        "token_usage_record" => {
            let (Some(ts), Some(usage)) = (
                parse_timestamp(record.get("timestamp")),
                Usage::read(payload.get("usage")),
            ) else {
                return;
            };
            if state.model.is_empty() || state.is_fork_copy(ts) {
                return;
            }
            match payload
                .get("response_id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                Some(response_id) => {
                    state.ledger_active = true;
                    let mut cumulative = state.last_cumulative.unwrap_or_default();
                    for p in std::mem::take(&mut state.pending) {
                        cumulative = cumulative.plus(p.usage);
                        let key = state.snapshot_key(p.timestamp, p.usage);
                        out.push(state.record(p.usage, p.timestamp, &p.model, p.speed, key));
                    }
                    state.last_cumulative = Some(cumulative.plus(usage));
                    let key = format!("codex:{}:{}", state.session_id, response_id);
                    out.push(state.record(usage, ts, &state.model, state.speed, key));
                }
                None => {
                    state.ledger_active = false;
                    state.pending.push(Pending {
                        timestamp: ts,
                        model: state.model.clone(),
                        speed: state.speed,
                        usage,
                    });
                }
            }
            return;
        }
        _ => {}
    }

    if payload_type == "thread_settings_applied" {
        state.speed = speed_of(payload.pointer("/thread_settings/service_tier"));
        return;
    }
    if payload_type != "token_count" {
        return;
    }
    let Some(info) = payload.get("info").filter(|i| i.is_object()) else {
        return;
    };
    let Some(ts) = parse_timestamp(record.get("timestamp")) else {
        return;
    };
    if state.model.is_empty() {
        return;
    }
    let last = Usage::read(info.get("last_token_usage"));
    let cumulative = Usage::read(info.get("total_token_usage").filter(|v| !v.is_null()));

    if state.is_fork_copy(ts) {
        // Copied history is billed in the parent, but still sets the child's baseline.
        if let Some(c) = cumulative {
            state.last_cumulative = Some(c);
        }
        state.last_signature = last;
        return;
    }
    if state.ledger_active {
        if let Some(c) = cumulative {
            state.last_cumulative = Some(c);
        }
        return;
    }

    let previous = state.last_cumulative;
    let pending = std::mem::take(&mut state.pending);
    if let Some(c) = cumulative {
        state.last_cumulative = Some(c);
    }
    let Some(last) = last else { return };
    // Zero-component counters report context size, not a request.
    if last.is_empty_request() {
        state.last_signature = None;
        return;
    }
    match (cumulative, previous) {
        // The same counters re-emitted (e.g. after the model becomes known).
        (Some(c), Some(p)) if c == p => return,
        (None, _) => {
            if state.last_signature == Some(last) {
                return;
            }
            state.last_cumulative = Some(previous.unwrap_or_default().plus(last));
        }
        _ => {}
    }
    state.last_signature = Some(last);

    // Unidentified ledger lines that fully explain the gap since the last snapshot
    // are billed individually (an interrupted turn can report several requests at once).
    if let (Some(c), Some(p)) = (cumulative, previous) {
        if !pending.is_empty() {
            let explained = pending
                .iter()
                .fold(Usage::default(), |acc, r| acc.plus(r.usage));
            if c.minus(p) == Some(explained) {
                for r in pending.into_iter().filter(|r| !r.usage.is_empty_request()) {
                    let key = state.snapshot_key(r.timestamp, r.usage);
                    out.push(state.record(r.usage, r.timestamp, &r.model, r.speed, key));
                }
                return;
            }
        }
    }

    let key = state.snapshot_key(ts, last);
    out.push(state.record(last, ts, &state.model, state.speed, key));
}

/// Latest `rate_limits` snapshot Codex logged (it rides along with `token_count` events).
pub fn latest_rate_limits(cfg: &Config) -> Option<(DateTime<Utc>, Value)> {
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for home in homes(cfg) {
        let dir = home.join("sessions");
        if !dir.is_dir() {
            continue;
        }
        for entry in walkdir::WalkDir::new(&dir).into_iter().flatten() {
            let p = entry.path();
            if p.extension().is_some_and(|e| e == "jsonl") {
                if let Some(modified) = entry.metadata().ok().and_then(|m| m.modified().ok()) {
                    files.push((modified, p.to_path_buf()));
                }
            }
        }
    }
    files.sort_by_key(|f| std::cmp::Reverse(f.0));

    for (_, path) in files.into_iter().take(25) {
        let mut latest: Option<(DateTime<Utc>, Value)> = None;
        super::for_each_marked_line(&path, &[b"\"rate_limits\""], |line| {
            let Ok(v) = serde_json::from_slice::<Value>(line) else {
                return;
            };
            let Some(limits) = v.pointer("/payload/rate_limits").filter(|l| l.is_object()) else {
                return;
            };
            if limits.get("primary").is_none_or(Value::is_null)
                && limits.get("secondary").is_none_or(Value::is_null)
            {
                return;
            }
            let id = limits.get("limit_id").and_then(Value::as_str);
            if id.is_some_and(|id| id != "codex") {
                return;
            }
            if let Some(ts) = parse_timestamp(v.get("timestamp")) {
                if latest.as_ref().is_none_or(|(t, _)| ts >= *t) {
                    latest = Some((ts, limits.clone()));
                }
            }
        });
        if latest.is_some() {
            return latest;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(lines: &[&str]) -> Vec<UsageRecord> {
        let mut state = State::default();
        let mut out = Vec::new();
        for line in lines {
            parse_line(&serde_json::from_str(line).unwrap(), &mut state, &mut out);
        }
        out
    }

    const META: &str = r#"{"timestamp":"2026-01-01T00:00:00Z","type":"session_meta","payload":{"id":"s1","cwd":"/work/app"}}"#;
    const TURN: &str = r#"{"timestamp":"2026-01-01T00:00:01Z","type":"turn_context","payload":{"model":"gpt-5","turn_id":"t1"}}"#;

    fn token_count(ts: &str, last: (u64, u64, u64), total: (u64, u64, u64)) -> String {
        format!(
            r#"{{"timestamp":"{ts}","type":"event_msg","payload":{{"type":"token_count","info":{{"last_token_usage":{{"input_tokens":{},"cached_input_tokens":{},"output_tokens":{},"total_tokens":{}}},"total_token_usage":{{"input_tokens":{},"cached_input_tokens":{},"output_tokens":{},"total_tokens":{}}}}}}}}}"#,
            last.0,
            last.1,
            last.2,
            last.0 + last.2,
            total.0,
            total.1,
            total.2,
            total.0 + total.2
        )
    }

    #[test]
    fn bills_each_request_once_and_skips_reemitted_counters() {
        let a = token_count("2026-01-01T00:00:02Z", (100, 40, 10), (100, 40, 10));
        let again = token_count("2026-01-01T00:00:03Z", (100, 40, 10), (100, 40, 10));
        let b = token_count("2026-01-01T00:00:04Z", (50, 0, 5), (150, 40, 15));
        let out = run(&[META, TURN, &a, &again, &b]);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].model, "gpt-5");
        assert_eq!(out[0].session_id, "s1");
        assert_eq!(out[0].project.as_deref(), Some("/work/app"));
        // input_tokens includes the cached part.
        assert_eq!(out[0].totals.input, 60);
        assert_eq!(out[0].totals.cache_read, 40);
        assert_eq!(out[1].totals.output, 5);
    }

    #[test]
    fn ignores_usage_before_a_model_is_known() {
        let a = token_count("2026-01-01T00:00:02Z", (100, 0, 10), (100, 0, 10));
        assert!(run(&[META, &a]).is_empty());
    }

    #[test]
    fn identified_ledger_records_win_over_snapshots() {
        let ledger = r#"{"timestamp":"2026-01-01T00:00:02Z","type":"token_usage_record","payload":{"response_id":"r1","usage":{"input_tokens":100,"output_tokens":10}}}"#;
        let snap = token_count("2026-01-01T00:00:03Z", (100, 0, 10), (100, 0, 10));
        let out = run(&[META, TURN, ledger, &snap]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].dedupe_key.as_deref(), Some("codex:s1:r1"));
    }

    #[test]
    fn fast_service_tier_is_carried_forward() {
        let settings = r#"{"timestamp":"2026-01-01T00:00:01Z","type":"event_msg","payload":{"type":"thread_settings_applied","thread_settings":{"service_tier":"priority"}}}"#;
        let a = token_count("2026-01-01T00:00:02Z", (100, 0, 10), (100, 0, 10));
        let out = run(&[META, TURN, settings, &a]);
        assert_eq!(out[0].speed, Speed::Fast);
    }
}
