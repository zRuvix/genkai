use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use rayon::prelude::*;

use crate::config::Config;
use crate::model::{Provider, UsageRecord};
use crate::providers::{self, antigravity, claude, codex, grok, muse, opencode, pi};

pub struct ScanResult {
    pub records: Vec<UsageRecord>,
    pub files_scanned: usize,
    pub sources: Vec<(Provider, PathBuf)>,
}

/// Folders a provider's history is read from (that exist on this machine).
pub fn source_dirs(cfg: &Config, provider: Provider) -> Vec<PathBuf> {
    match provider {
        Provider::Claude => claude::data_dirs(cfg),
        Provider::Codex => codex::data_dirs(cfg),
        Provider::Grok => grok::data_dirs(),
        Provider::OpenCode => opencode::data_dirs(),
        Provider::Antigravity => antigravity::data_dirs(),
        Provider::Pi => pi::data_dirs(),
        Provider::Muse => muse::data_dirs(),
        Provider::Cursor => vec![],
    }
}

fn files_in(provider: Provider, dir: &Path, since: Option<DateTime<Utc>>) -> Vec<PathBuf> {
    match provider {
        Provider::OpenCode => opencode::files(dir, since),
        Provider::Antigravity => antigravity::files(dir, since),
        _ => providers::walk_files(dir, since, &["jsonl"]),
    }
}

fn parse(provider: Provider, path: &Path, since: Option<DateTime<Utc>>) -> Vec<UsageRecord> {
    match provider {
        Provider::Claude => claude::parse_file(path),
        Provider::Codex => codex::parse_file(path),
        Provider::Grok => grok::parse_file(path),
        Provider::OpenCode => opencode::parse_file(path, since),
        Provider::Antigravity => antigravity::parse_file(path, since),
        Provider::Pi => pi::parse_file(path),
        Provider::Muse => muse::parse_file(path),
        Provider::Cursor => vec![],
    }
}

pub fn scan(cfg: &Config, providers: &[Provider], since: Option<DateTime<Utc>>) -> ScanResult {
    let mut jobs: Vec<(Provider, PathBuf)> = Vec::new();
    let mut sources = Vec::new();
    for &provider in providers {
        for dir in source_dirs(cfg, provider) {
            jobs.extend(
                files_in(provider, &dir, since)
                    .into_iter()
                    .map(|f| (provider, f)),
            );
            sources.push((provider, dir));
        }
    }
    let files_scanned = jobs.len();

    let parsed: Vec<UsageRecord> = jobs
        .par_iter()
        .flat_map_iter(|(provider, path)| parse(*provider, path, since))
        .collect();

    let mut records = dedupe(parsed);
    if let Some(since) = since {
        records.retain(|r| r.timestamp >= since);
    }
    for r in &mut records {
        if let Some(target) = cfg.model_map.get(&r.model) {
            r.model = target.clone();
        }
    }
    records.sort_by_key(|r| r.timestamp);
    ScanResult {
        records,
        files_scanned,
        sources,
    }
}

/// Records that share a key are the same request seen twice.
/// Claude and Antigravity repeat a request with growing counts, so the max of each channel wins;
/// for the others (a log copied into two places) the first copy is kept.
fn dedupe(records: Vec<UsageRecord>) -> Vec<UsageRecord> {
    let mut out: Vec<UsageRecord> = Vec::with_capacity(records.len());
    let mut merged: HashMap<String, usize> = HashMap::new();
    let mut seen: HashSet<String> = HashSet::new();
    for record in records {
        let Some(key) = record.dedupe_key.clone() else {
            out.push(record);
            continue;
        };
        match record.provider {
            Provider::Claude | Provider::Antigravity => match merged.get(&key) {
                Some(&i) => {
                    let existing = &mut out[i];
                    existing.totals.max_merge(&record.totals);
                    existing.cache_write_1h = existing.cache_write_1h.max(record.cache_write_1h);
                    if existing.reported_cost.is_none() {
                        existing.reported_cost = record.reported_cost;
                    }
                }
                None => {
                    merged.insert(key, out.len());
                    out.push(record);
                }
            },
            _ => {
                if seen.insert(key) {
                    out.push(record);
                }
            }
        }
    }
    out
}
