use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Deserialize;

/// Optional user config, read from `<config dir>/genkai/config.json` or `$GENKAI_CONFIG`.
///
/// ```json
/// {
///   "prices": { "my-model": { "input": 3, "output": 15, "cacheRead": 0.3, "cacheWrite": 3.75 } },
///   "modelMap": { "claude-preview-x": "claude-sonnet-4-5" },
///   "claudeDirs": ["~/.claude"],
///   "codexDirs": ["~/.codex"]
/// }
/// ```
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    /// USD per million tokens, keyed by model id as it appears in the logs.
    pub prices: HashMap<String, PriceOverride>,
    /// Merge alias/preview model ids into another model's totals (and price).
    pub model_map: HashMap<String, String>,
    /// Claude config homes (the folder that holds `projects/`).
    pub claude_dirs: Vec<String>,
    /// Codex homes (the folder that holds `sessions/`).
    pub codex_dirs: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PriceOverride {
    pub input: f64,
    pub output: f64,
    pub cache_read: Option<f64>,
    pub cache_write: Option<f64>,
}

pub fn config_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("GENKAI_CONFIG") {
        return Some(PathBuf::from(p));
    }
    dirs::config_dir().map(|d| d.join("genkai").join("config.json"))
}

pub fn cache_dir() -> Option<PathBuf> {
    dirs::cache_dir().map(|d| d.join("genkai"))
}

pub fn load() -> Result<Config> {
    let Some(path) = config_path() else {
        return Ok(Config::default());
    };
    if !path.exists() {
        return Ok(Config::default());
    }
    let text =
        std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))
}

/// Expands a leading `~` to the home directory.
pub fn expand_home(raw: &str) -> PathBuf {
    let raw = raw.trim();
    if raw == "~" {
        return dirs::home_dir().unwrap_or_else(|| PathBuf::from(raw));
    }
    if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest);
        }
    }
    PathBuf::from(raw)
}

pub fn push_unique(out: &mut Vec<PathBuf>, path: PathBuf) {
    let exists = |p: &Path| out.iter().any(|o| o == p);
    if path.is_dir() && !exists(&path) {
        out.push(path);
    }
}
