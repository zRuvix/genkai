//! Antigravity keeps one SQLite database per conversation under
//! `~/.gemini/antigravity*/conversations/<id>.db`. Usage is protobuf inside blobs in the
//! `gen_metadata` and `steps` tables. Field numbers follow t3code's reader, which was
//! cross-checked against ccusage and agent-cost-dashboard.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use chrono::{DateTime, TimeZone, Utc};
use regex::Regex;
use rusqlite::{Connection, OpenFlags};

use crate::config::{expand_home, push_unique};
use crate::model::{Provider, Speed, Totals, UsageRecord};

pub fn data_dirs() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = std::env::var("ANTIGRAVITY_DATA_DIR")
        .ok()
        .map(|v| {
            v.split(',')
                .filter(|s| !s.trim().is_empty())
                .map(expand_home)
                .collect()
        })
        .unwrap_or_default();
    if roots.is_empty() {
        if let Some(h) = dirs::home_dir() {
            roots.push(h.join(".gemini").join("antigravity"));
            roots.push(h.join(".gemini").join("antigravity-cli"));
            roots.push(h.join(".config").join("antigravity"));
        }
    }
    let mut out = Vec::new();
    for r in roots {
        push_unique(&mut out, r.join("conversations"));
    }
    out
}

/// New rows land in the `-wal` file first, so a database counts as changed if either file is newer.
pub fn files(dir: &Path, since: Option<DateTime<Utc>>) -> Vec<PathBuf> {
    let modified = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    super::walk_files(dir, None, &["db"])
        .into_iter()
        .filter(|p| match since {
            None => true,
            Some(since) => {
                let since: std::time::SystemTime = since.into();
                let mut wal = p.clone().into_os_string();
                wal.push("-wal");
                [modified(p), modified(Path::new(&wal))]
                    .into_iter()
                    .flatten()
                    .any(|m| m >= since)
            }
        })
        .collect()
}

// ---------------------------------------------------------------- protobuf

#[derive(Clone)]
enum F<'a> {
    Num(u64),
    Bytes(&'a [u8]),
}

type Fields<'a> = HashMap<u32, Vec<F<'a>>>;

fn varint(b: &[u8], at: &mut usize) -> Option<u64> {
    let mut value = 0u64;
    for shift in (0..70).step_by(7) {
        let byte = *b.get(*at)?;
        *at += 1;
        if shift == 63 && byte > 1 {
            return None;
        }
        value |= ((byte & 127) as u64) << shift;
        if byte < 128 {
            return Some(value);
        }
    }
    None
}

fn fields(b: &[u8]) -> Option<Fields<'_>> {
    let mut at = 0;
    let mut out: Fields = HashMap::new();
    while at < b.len() {
        let tag = varint(b, &mut at)?;
        let number = (tag >> 3) as u32;
        let wire = tag & 7;
        if number == 0 {
            return None;
        }
        let value = match wire {
            0 => F::Num(varint(b, &mut at)?),
            1 | 5 | 2 => {
                let len = if wire == 2 {
                    varint(b, &mut at)? as usize
                } else if wire == 1 {
                    8
                } else {
                    4
                };
                if len > b.len() - at {
                    return None;
                }
                let slice = &b[at..at + len];
                at += len;
                if wire != 2 {
                    continue;
                }
                F::Bytes(slice)
            }
            _ => return None,
        };
        out.entry(number).or_default().push(value);
    }
    Some(out)
}

fn num(f: &Fields, k: u32) -> u64 {
    match f.get(&k).and_then(|v| v.first()) {
        Some(F::Num(n)) => *n,
        _ => 0,
    }
}
fn bytes<'a>(f: &Fields<'a>, k: u32) -> Option<&'a [u8]> {
    match f.get(&k).and_then(|v| v.first()) {
        Some(F::Bytes(b)) => Some(b),
        _ => None,
    }
}
fn nested<'a>(f: &Fields<'a>, k: u32) -> Fields<'a> {
    bytes(f, k).and_then(fields).unwrap_or_default()
}
fn text(f: &Fields, k: u32) -> String {
    bytes(f, k)
        .and_then(|b| std::str::from_utf8(b).ok())
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}
fn timestamp(f: &Fields) -> Option<i64> {
    let s = num(f, 1);
    (s > 0).then(|| s as i64 * 1000 + (num(f, 2) / 1_000_000) as i64)
}

// ---------------------------------------------------------------- models

/// Offline names for model ids; names found in the metadata take precedence.
const MODEL_IDS: &[(u64, &str)] = &[
    (246, "gemini-2.5-pro"),
    (312, "gemini-2.5-flash"),
    (313, "gemini-2.5-flash-thinking"),
    (329, "gemini-2.5-flash-thinking"),
    (330, "gemini-2.5-flash-lite"),
    (281, "claude-sonnet-4"),
    (282, "claude-sonnet-4"),
    (290, "claude-opus-4"),
    (291, "claude-opus-4"),
    (333, "claude-sonnet-4-5"),
    (334, "claude-sonnet-4-5"),
    (340, "claude-haiku-4-5"),
    (341, "claude-haiku-4-5"),
    (342, "gpt-oss-120b-medium"),
    (1026, "claude-opus-4-6"),
    (1035, "claude-sonnet-4-6"),
    (1016, "gemini-3.1-pro"),
    (1036, "gemini-3.1-pro"),
    (1037, "gemini-3.1-pro"),
    (1018, "gemini-3-flash-preview"),
    (1084, "gemini-3-flash-preview"),
    (1047, "gemini-3-flash-preview"),
    (1020, "gemini-3.5-flash-medium"),
    (1021, "gemini-3.1-flash-image"),
    (1050, "gemini-3.1-flash-lite"),
    (1071, "gemini-3.6-flash-high"),
    (1072, "gemini-3.6-flash-medium"),
    (1073, "gemini-3.6-flash-low"),
    (1132, "gemini-3.5-flash-high"),
    (1133, "gemini-3.5-flash-high"),
    (1187, "gemini-3.5-flash-extra-low"),
    (1196, "gemini-3.6-flash"),
    (1266, "gemini-3.6-flash"),
    (1298, "gemini-3.7-flash-high"),
    (1299, "gemini-3.7-flash-medium"),
    (1300, "gemini-3.7-flash-low"),
    (1301, "gemini-3.7-flash-tiered"),
    (1318, "gemini-3.8-flash-high"),
    (1319, "gemini-3.8-flash-medium"),
    (1320, "gemini-3.8-flash-low"),
    (1322, "gemini-3.8-flash-tiered"),
    (1402, "claude-opus-5-5"),
    (1417, "gemini-4-argon"),
    (1418, "gemini-4-argon"),
    (1419, "gemini-4-argon"),
    (1427, "gemini-4-carbon"),
    (1437, "gemini-4-carbon"),
    (1525, "gemini-4-hydrogen"),
    (1526, "gemini-4-hydrogen"),
    (1527, "gemini-4-hydrogen"),
    (1532, "gemini-4-neon"),
    (1533, "gemini-4-neon"),
    (1537, "gemini-pro-orchestrator-neon"),
    (1667, "gemini-pro-orchestrator"),
    (1669, "gemini-4-hydrogen-orchestrator"),
    (1681, "gemini-pro-orchestrator-argon"),
];

fn is_concrete(model: &str) -> bool {
    static CONCRETE: OnceLock<Regex> = OnceLock::new();
    static ROUTER: OnceLock<Regex> = OnceLock::new();
    CONCRETE
        .get_or_init(|| Regex::new(r"^(?:gemini-\d|claude-(?:sonnet|opus|haiku)-\d|gpt-)").unwrap())
        .is_match(model)
        && !ROUTER
            .get_or_init(|| Regex::new(r"^gemini-3-flash-(?:agent(?:-[ab])?|[ab])$").unwrap())
            .is_match(model)
}

/// "Claude 4.5 Sonnet (Thinking)" → "claude-sonnet-4-5-thinking".
fn model_name(name: &str) -> String {
    static PAREN: OnceLock<Regex> = OnceLock::new();
    static CLAUDE: OnceLock<Regex> = OnceLock::new();
    if name.is_empty() {
        return String::new();
    }
    let lower = name.to_lowercase();
    let n = PAREN
        .get_or_init(|| Regex::new(r"\s*\(([^)]*)\)\s*$").unwrap())
        .replace(&lower, "-$1");
    let n = n.split_whitespace().collect::<Vec<_>>().join("-");
    if n.starts_with("claude-") {
        CLAUDE
            .get_or_init(|| Regex::new(r"^claude-(\d+(?:\.\d+)?)-(sonnet|opus|haiku)").unwrap())
            .replace(&n, "claude-$2-$1")
            .replace('.', "-")
    } else {
        n
    }
}

struct Meta<'a> {
    model: String,
    model_id: u64,
    timestamp: Option<i64>,
    usages: Vec<Fields<'a>>,
}

fn metadata(b: &[u8], step: bool) -> Option<Meta<'_>> {
    let root = fields(b)?;
    if !step && bytes(&root, 1).is_none() {
        return None;
    }
    let data = if step { root } else { nested(&root, 1) };
    let model = if step {
        nested(&data, 24)
    } else {
        data.clone()
    };
    let primary = bytes(&data, if step { 9 } else { 4 }).and_then(fields);
    let mut usages: Vec<Fields> = primary.iter().cloned().collect();
    for retry in data
        .get(&(if step { 28 } else { 17 }))
        .into_iter()
        .flatten()
    {
        if let F::Bytes(r) = retry {
            if let Some(u) = fields(r).and_then(|f| bytes(&f, 2)).and_then(fields) {
                usages.push(u);
            }
        }
    }
    let names: Vec<String> = [
        text(&model, if step { 12 } else { 19 }),
        text(&model, if step { 8 } else { 21 }),
    ]
    .iter()
    .map(|n| model_name(n))
    .collect();
    let chosen = names
        .iter()
        .find(|n| is_concrete(n))
        .or_else(|| {
            names
                .iter()
                .find(|n| !n.is_empty() && !n.starts_with("model_") && !n.starts_with("model-"))
        })
        .cloned()
        .unwrap_or_default();
    let model_id = match num(&model, if step { 1 } else { 3 }) {
        0 => primary.as_ref().map(|p| num(p, 1)).unwrap_or(0),
        id => id,
    };
    let timestamp = if step {
        timestamp(&nested(&data, 8)).or_else(|| timestamp(&nested(&data, 1)))
    } else {
        timestamp(&nested(&nested(&data, 9), 4))
    };
    Some(Meta {
        model: chosen,
        model_id,
        timestamp,
        usages,
    })
}

pub fn parse_file(path: &Path, since: Option<DateTime<Utc>>) -> Vec<UsageRecord> {
    read(path, since).unwrap_or_default()
}

fn read(path: &Path, since: Option<DateTime<Utc>>) -> rusqlite::Result<Vec<UsageRecord>> {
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
    let has = |t: &str| tables.iter().any(|x| x == t);
    if !has("gen_metadata") && !has("steps") {
        return Ok(vec![]); // e.g. conversation_summaries.db
    }
    let session = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string();
    let file_ms = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);

    let load = |sql: &str| -> rusqlite::Result<Vec<(i64, Vec<u8>)>> {
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, Option<Vec<u8>>>(1)?))
        })?;
        Ok(rows
            .flatten()
            .filter_map(|(i, d)| d.map(|d| (i, d)))
            .collect())
    };
    let gens = if has("gen_metadata") {
        load("SELECT idx, data FROM gen_metadata ORDER BY idx")?
    } else {
        vec![]
    };
    let steps = if has("steps") {
        load("SELECT idx, metadata FROM steps ORDER BY idx")?
    } else {
        vec![]
    };
    let mut trajectory: Option<i64> = None;
    if has("trajectory_metadata_blob") {
        for (_, blob) in load("SELECT 0, data FROM trajectory_metadata_blob")? {
            if trajectory.is_none() {
                trajectory = fields(&blob).and_then(|f| timestamp(&nested(&f, 2)));
            }
        }
    }

    let gen_meta: Vec<(i64, Meta)> = gens
        .iter()
        .filter_map(|(i, b)| Some((*i, metadata(b, false)?)))
        .collect();
    let step_meta: Vec<(i64, Meta)> = steps
        .iter()
        .filter_map(|(i, b)| Some((*i, metadata(b, true)?)))
        .collect();

    // Model names learned from this conversation's own metadata.
    let mut learned: HashMap<u64, String> = HashMap::new();
    for (_, m) in gen_meta.iter().chain(step_meta.iter()) {
        if m.model_id > 0 && is_concrete(&m.model) {
            learned.entry(m.model_id).or_insert_with(|| m.model.clone());
        }
    }
    let by_idx: HashMap<i64, &Meta> = gen_meta.iter().map(|(i, m)| (*i, m)).collect();

    let mut out = Vec::new();
    for (source, entries) in [("step", &step_meta), ("generation", &gen_meta)] {
        for (index, (idx, entry)) in entries.iter().enumerate() {
            for (ui, usage) in entry.usages.iter().enumerate() {
                let model_id = match num(usage, 1) {
                    0 => entry.model_id,
                    id => id,
                };
                let matches = |m: &Meta| model_id == 0 || m.model_id == model_id;
                let generation = if source == "step" {
                    by_idx.get(idx).copied()
                } else {
                    None
                };
                let mut model = if matches(entry) && !entry.model.is_empty() {
                    entry.model.clone()
                } else {
                    generation
                        .filter(|g| matches(g))
                        .map(|g| g.model.clone())
                        .unwrap_or_default()
                };
                if !is_concrete(&model) {
                    let fallback = learned.get(&model_id).cloned().or_else(|| {
                        MODEL_IDS
                            .iter()
                            .find(|(id, _)| *id == model_id)
                            .map(|(_, n)| n.to_string())
                    });
                    model = fallback.unwrap_or(if model.is_empty() {
                        if model_id > 0 {
                            format!("antigravity-model-{model_id}")
                        } else {
                            "antigravity-unknown".into()
                        }
                    } else {
                        model
                    });
                }
                let output = num(usage, 3).max(num(usage, 9) + num(usage, 10));
                let totals = Totals {
                    input: num(usage, 2),
                    cache_read: num(usage, 5),
                    cache_write: num(usage, 4),
                    output,
                    reasoning: num(usage, 9).min(output),
                };
                if totals.total() == 0 {
                    continue;
                }
                let ms = entry.timestamp.or(trajectory).unwrap_or(file_ms);
                let Some(ts) = Utc.timestamp_millis_opt(ms).single() else {
                    continue;
                };
                if since.is_some_and(|s| ts < s) {
                    continue;
                }
                let key = [11, 12, 7]
                    .iter()
                    .map(|k| text(usage, *k))
                    .find(|id| !id.is_empty())
                    .map(|id| format!("antigravity:{id}"))
                    .unwrap_or_else(|| format!("antigravity:{session}:{source}:{index}:{ui}"));
                out.push(UsageRecord {
                    provider: Provider::Antigravity,
                    timestamp: ts,
                    model: rate_model(&model),
                    session_id: session.clone(),
                    project: None,
                    totals,
                    cache_write_1h: 0,
                    reported_cost: None,
                    speed: Speed::Standard,
                    dedupe_key: Some(key),
                });
            }
        }
    }
    Ok(out)
}

/// Effort and routing variants share the base model's price, so they are merged under it.
fn rate_model(model: &str) -> String {
    static SUFFIX: OnceLock<Regex> = OnceLock::new();
    static FLASH_ROUTER: OnceLock<Regex> = OnceLock::new();
    if FLASH_ROUTER
        .get_or_init(|| Regex::new(r"^gemini-3-flash-(?:agent(?:-[ab])?|[ab])$").unwrap())
        .is_match(model)
    {
        return "gemini-3.5-flash".into();
    }
    match model {
        "gemini-3.7-flash-safety-le" => return "gemini-3.7-flash".into(),
        "gemini-pro-orchestrator-neon" => return "gemini-4-neon".into(),
        "gemini-pro-orchestrator-argon" | "gemini-pro-orchestrator-g1-pro" => {
            return "gemini-4-argon".into()
        }
        "gemini-pro-orchestrator" => return "gemini-4-carbon".into(),
        _ => {}
    }
    let base = SUFFIX
        .get_or_init(|| Regex::new(r"-(?:extra-low|low|medium|high|tiered|control|thinking|agent|orchestrator|trial|n|r)$").unwrap())
        .replace(model, "")
        .to_string();
    if base == "gemini-3-flash" {
        "gemini-3-flash-preview".into()
    } else {
        base
    }
}
