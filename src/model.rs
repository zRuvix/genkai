use chrono::{DateTime, Utc};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Claude,
    Codex,
    Grok,
    #[value(name = "opencode")]
    #[serde(rename = "opencode")]
    OpenCode,
    Antigravity,
    Pi,
    Muse,
    /// Limits only: Cursor keeps usage history on its servers, not on disk.
    Cursor,
}

impl Provider {
    pub const ALL: [Provider; 8] = [
        Provider::Claude,
        Provider::Codex,
        Provider::Grok,
        Provider::OpenCode,
        Provider::Antigravity,
        Provider::Pi,
        Provider::Muse,
        Provider::Cursor,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Provider::Claude => "claude",
            Provider::Codex => "codex",
            Provider::Grok => "grok",
            Provider::OpenCode => "opencode",
            Provider::Antigravity => "antigravity",
            Provider::Pi => "pi",
            Provider::Muse => "muse",
            Provider::Cursor => "cursor",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Provider::Claude => "Claude Code",
            Provider::Codex => "Codex",
            Provider::Grok => "Grok Build",
            Provider::OpenCode => "OpenCode",
            Provider::Antigravity => "Antigravity",
            Provider::Pi => "Pi",
            Provider::Muse => "Muse Code",
            Provider::Cursor => "Cursor",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Speed {
    #[default]
    Standard,
    Fast,
    Ultrafast,
}

/// Token counts for one request (or a sum of many).
/// `input` is the uncached part only; `reasoning` is already inside `output`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Totals {
    pub input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub output: u64,
    pub reasoning: u64,
}

impl Totals {
    pub fn total(&self) -> u64 {
        self.input + self.cache_read + self.cache_write + self.output
    }

    pub fn prompt(&self) -> u64 {
        self.input + self.cache_read + self.cache_write
    }

    pub fn add(&mut self, other: &Totals) {
        self.input += other.input;
        self.cache_read += other.cache_read;
        self.cache_write += other.cache_write;
        self.output += other.output;
        self.reasoning += other.reasoning;
    }

    /// Claude repeats a message once per content block, sometimes with growing counts.
    pub fn max_merge(&mut self, other: &Totals) {
        self.input = self.input.max(other.input);
        self.cache_read = self.cache_read.max(other.cache_read);
        self.cache_write = self.cache_write.max(other.cache_write);
        self.output = self.output.max(other.output);
        self.reasoning = self.reasoning.max(other.reasoning);
    }

    pub fn cache_hit_rate(&self) -> Option<f64> {
        let prompt = self.prompt();
        (prompt > 0).then(|| self.cache_read as f64 / prompt as f64)
    }
}

#[derive(Clone, Debug)]
pub struct UsageRecord {
    pub provider: Provider,
    pub timestamp: DateTime<Utc>,
    pub model: String,
    pub session_id: String,
    pub project: Option<String>,
    pub totals: Totals,
    /// Part of `totals.cache_write` written with a 1-hour TTL (Claude only).
    pub cache_write_1h: u64,
    pub reported_cost: Option<f64>,
    pub speed: Speed,
    pub dedupe_key: Option<String>,
}

pub fn token_count(value: Option<&serde_json::Value>) -> u64 {
    match value.and_then(|v| v.as_f64()) {
        Some(n) if n.is_finite() && n > 0.0 => n.trunc() as u64,
        _ => 0,
    }
}

pub fn parse_timestamp(value: Option<&serde_json::Value>) -> Option<DateTime<Utc>> {
    let s = value?.as_str()?;
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|d| d.with_timezone(&Utc))
}
