//! Minute buckets let the panel switch ranges locally and group usage across local midnights.

use std::collections::{HashMap, HashSet};

use anyhow::{Context, Result};
use chrono::{DateTime, Duration, Utc};
use serde::Serialize;

use crate::config::Config;
use crate::limits::{self, ProviderLimits};
use crate::model::{Provider, Speed};
use crate::pricing::{self, CostSource, Pricer};
use crate::scan;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInfo {
    pub id: Provider,
    pub label: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardData {
    pub generated_at: chrono::DateTime<Utc>,
    pub days: i64,
    pub price_source: String,
    pub providers: Vec<ProviderInfo>,
    pub models: Vec<String>,
    /// Column names of each bucket row, so the page does not hard-code positions.
    pub bucket_columns: &'static [&'static str],
    pub buckets: Vec<Vec<f64>>,
    /// `[minute, providerIndex, sessionIndex]` for every minute a session was active.
    pub session_minutes: Vec<(i64, usize, usize)>,
    pub limits: Vec<ProviderLimits>,
    pub unpriced_models: Vec<String>,
    pub files_scanned: usize,
}

const COLUMNS: &[&str] = &[
    "minute",
    "provider",
    "model",
    "speed",
    "input",
    "cacheRead",
    "cacheWrite",
    "output",
    "reasoning",
    "costInput",
    "costCacheRead",
    "costCacheWrite",
    "costOutput",
    "costOther",
    "premium",
    "savings",
    "requests",
    "unpriced",
];

pub fn history_start(now: DateTime<Utc>, days: i64) -> Result<DateTime<Utc>> {
    Duration::try_days(days)
        .and_then(|duration| now.checked_sub_signed(duration))
        .context("--days is outside the supported date range")
}

pub fn build(
    cfg: &Config,
    providers: &[Provider],
    offline: bool,
    days: i64,
) -> Result<DashboardData> {
    let now = Utc::now();
    let since = history_start(now, days)?;
    let scanned = scan::scan(cfg, providers, Some(since));
    let limits = limits::read_all(cfg, providers, offline);
    // Only providers with usage in the window or limits to show appear in the panel.
    let active: Vec<Provider> = providers
        .iter()
        .copied()
        .filter(|p| {
            scanned.records.iter().any(|r| r.provider == *p)
                || limits.iter().any(|l| l.provider == *p)
        })
        .collect();
    let providers = active.as_slice();
    let pricer = Pricer::new(pricing::load_table(offline, false), &cfg.prices);

    let mut model_index: HashMap<String, usize> = HashMap::new();
    let mut models: Vec<String> = Vec::new();
    let mut session_index: HashMap<String, usize> = HashMap::new();
    let mut buckets: HashMap<(i64, usize, usize, usize), Vec<f64>> = HashMap::new();
    let mut session_minutes = HashSet::new();
    let mut unpriced: HashSet<String> = HashSet::new();

    for record in &scanned.records {
        let cost = pricer.price(record);
        let minute = record.timestamp.timestamp().div_euclid(60);
        let p = providers
            .iter()
            .position(|x| *x == record.provider)
            .unwrap_or(0);
        let m = *model_index.entry(record.model.clone()).or_insert_with(|| {
            models.push(record.model.clone());
            models.len() - 1
        });
        let speed = match record.speed {
            Speed::Standard => 0,
            Speed::Fast => 1,
            Speed::Ultrafast => 2,
        };
        let row = buckets.entry((minute, p, m, speed)).or_insert_with(|| {
            let mut v = vec![0.0; COLUMNS.len()];
            v[0] = minute as f64;
            v[1] = p as f64;
            v[2] = m as f64;
            v[3] = speed as f64;
            v
        });
        let t = &record.totals;
        let values = [
            t.input as f64,
            t.cache_read as f64,
            t.cache_write as f64,
            t.output as f64,
            t.reasoning as f64,
            cost.by_type[0],
            cost.by_type[1],
            cost.by_type[2],
            cost.by_type[3],
            cost.other_usd(),
            cost.premium_usd,
            cost.cache_savings_usd,
            1.0,
            if cost.source == CostSource::Unpriced {
                1.0
            } else {
                0.0
            },
        ];
        for (slot, v) in row[4..].iter_mut().zip(values) {
            *slot += v;
        }
        if cost.source == CostSource::Unpriced {
            unpriced.insert(record.model.clone());
        }
        if !record.session_id.is_empty() {
            let key = format!("{:?}:{}", record.provider, record.session_id);
            let next = session_index.len();
            let s = *session_index.entry(key).or_insert(next);
            session_minutes.insert((minute, p, s));
        }
    }

    let mut buckets: Vec<Vec<f64>> = buckets.into_values().collect();
    buckets.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut unpriced_models: Vec<String> = unpriced.into_iter().collect();
    unpriced_models.sort();

    Ok(DashboardData {
        generated_at: now,
        days,
        price_source: pricer.table().source.clone(),
        providers: providers
            .iter()
            .map(|p| ProviderInfo {
                id: *p,
                label: p.label(),
            })
            .collect(),
        models,
        bucket_columns: COLUMNS,
        buckets,
        session_minutes: session_minutes.into_iter().collect(),
        limits,
        unpriced_models,
        files_scanned: scanned.files_scanned,
    })
}
