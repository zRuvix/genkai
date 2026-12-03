//! OpenCode keeps messages in `<data>/opencode/opencode*.db` (table `message`, or
//! `session_message` in OpenCode 2), and older versions in `storage/message/**/*.json`.
//! Assistant messages carry `tokens` { input, output, reasoning, cache { read, write } }.

use std::path::{Path, PathBuf};

use chrono::{DateTime, TimeZone, Utc};
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;

use crate::config::{expand_home, push_unique};
use crate::model::{token_count, Provider, Speed, Totals, UsageRecord};

pub fn data_dirs() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = std::env::var("OPENCODE_DATA_DIR")
        .ok()
        .map(|v| {
            v.split(',')
                .filter(|s| !s.trim().is_empty())
                .map(expand_home)
                .collect()
        })
        .unwrap_or_default();
    if roots.is_empty() {
        let data = match std::env::var("XDG_DATA_HOME") {
            Ok(d) if !d.trim().is_empty() => expand_home(&d),
            _ => match dirs::home_dir() {
                Some(h) => h.join(".local").join("share"),
                None => return vec![],
            },
        };
        roots.push(data.join("opencode"));
    }
    let mut out = Vec::new();
    for r in roots {
        push_unique(&mut out, r);
    }
    out
}

/// The databases plus legacy per-message JSON files changed since `since`.
pub fn files(dir: &Path, since: Option<DateTime<Utc>>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            name.starts_with("opencode") && name.ends_with(".db") && p.is_file()
        })
        .collect();
    out.extend(super::walk_files(
        &dir.join("storage").join("message"),
        since,
        &["json"],
    ));
    out
}

pub fn parse_file(path: &Path, since: Option<DateTime<Utc>>) -> Vec<UsageRecord> {
    if path.extension().is_some_and(|e| e == "json") {
        let id = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        return std::fs::read_to_string(path)
            .ok()
            .and_then(|text| parse_message(&text, &id, "", None))
            .into_iter()
            .collect();
    }
    read_database(path, since).unwrap_or_default()
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

fn parse_message(
    source: &str,
    id: &str,
    session: &str,
    created: Option<i64>,
) -> Option<UsageRecord> {
    let m: Value = serde_json::from_str(source).ok()?;
    if let Some(role) = m.get("role").and_then(Value::as_str) {
        if role != "assistant" {
            return None;
        }
    }
    let tokens = m.get("tokens")?;
    let model_ref = m.get("model").cloned().unwrap_or(Value::Null);
    let model = [
        text(&model_ref, "id"),
        text(&model_ref, "modelID"),
        text(&m, "modelID"),
    ]
    .into_iter()
    .find(|s| !s.is_empty())?
    .to_string();
    let provider_id = [text(&model_ref, "providerID"), text(&m, "providerID")]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or("");
    let ms = m
        .pointer("/time/created")
        .and_then(Value::as_i64)
        .or(created)?;
    let timestamp = Utc.timestamp_millis_opt(ms).single()?;
    let reasoning = token_count(tokens.get("reasoning"));
    let totals = Totals {
        input: token_count(tokens.get("input")),
        cache_read: token_count(tokens.pointer("/cache/read")),
        cache_write: token_count(tokens.pointer("/cache/write")),
        output: token_count(tokens.get("output")) + reasoning,
        reasoning,
    };
    if totals.total() == 0 {
        return None;
    }
    // OpenCode records 0 for unknown rates and subscriptions alike; only its own free models are truly free.
    let free = matches!(provider_id, "opencode" | "opencode-go") && model.ends_with("-free");
    let cost = m
        .get("cost")
        .and_then(Value::as_f64)
        .filter(|c| c.is_finite() && (*c > 0.0 || (free && *c == 0.0)));
    let id = if id.is_empty() { text(&m, "id") } else { id };
    let session = if session.is_empty() {
        text(&m, "sessionID")
    } else {
        session
    };
    Some(UsageRecord {
        provider: Provider::OpenCode,
        timestamp,
        model,
        session_id: session.to_string(),
        project: None,
        totals,
        cache_write_1h: 0,
        reported_cost: cost,
        speed: Speed::Standard,
        dedupe_key: (!id.is_empty()).then(|| format!("opencode:{id}")),
    })
}

fn read_database(path: &Path, since: Option<DateTime<Utc>>) -> rusqlite::Result<Vec<UsageRecord>> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.busy_timeout(std::time::Duration::from_millis(200))?;
    let tables: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")?
        .query_map([], |r| r.get(0))?
        .flatten()
        .collect();
    let since_ms = since.map(|s| s.timestamp_millis()).unwrap_or(0);
    let mut out = Vec::new();
    for table in ["message", "session_message"] {
        if !tables.iter().any(|t| t == table) {
            continue;
        }
        let columns: Vec<String> = conn
            .prepare(&format!("PRAGMA table_info({table})"))?
            .query_map([], |r| r.get::<_, String>(1))?
            .flatten()
            .collect();
        let has = |c: &str| columns.iter().any(|x| x == c);
        let created = if has("time_created") {
            "time_created"
        } else {
            "NULL"
        };
        let mut filters = vec![
            // Project only the fields usage needs: message bodies can be very large.
            "typeof(data) = 'text' AND json_valid(data) AND (json_type(data, '$.role') IS NULL OR data ->> '$.role' = 'assistant')".to_string(),
        ];
        if table == "session_message" && has("type") {
            filters.push("type IN ('assistant', 'compaction')".into());
        }
        if created != "NULL" {
            filters.push(format!("time_created >= {since_ms}"));
        }
        let sql = format!(
            "SELECT id, session_id, {created}, json_object(
               'tokens', data -> '$.tokens', 'cost', data -> '$.cost', 'model', data -> '$.model',
               'modelID', data -> '$.modelID', 'providerID', data -> '$.providerID',
               'time', data -> '$.time', 'id', data -> '$.id', 'sessionID', data -> '$.sessionID')
             FROM {table} WHERE {}",
            filters.join(" AND ")
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                r.get::<_, Option<i64>>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        for (id, session, created, data) in rows.flatten() {
            if let Some(rec) = parse_message(&data, &id, &session, created) {
                out.push(rec);
            }
        }
    }
    Ok(out)
}
