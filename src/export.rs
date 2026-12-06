use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::Path;

use anyhow::{Context, Result};
use chrono::Utc;
use serde_json::{json, Value};

use crate::config::Config;
use crate::model::Provider;
use crate::pricing::{self, Pricer};
use crate::report::{self, Group, Report};
use crate::{limits, parse_range, scan};

#[derive(Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Section {
    All,
    Cost,
    Tokens,
    #[value(alias = "limit")]
    Limits,
}

pub fn run(
    cfg: &Config,
    providers: &[Provider],
    offline: bool,
    range: Option<&str>,
    sections: &[Section],
    output: Option<&Path>,
) -> Result<()> {
    let now = Utc::now();
    let wants = |section| sections.contains(&section) || sections.contains(&Section::All);
    let include_usage = wants(Section::Cost) || wants(Section::Tokens);
    let mut data = json!({
        "generatedAt": now,
        "providers": providers,
        "range": null,
        "since": null,
        "interval": null,
    });

    if include_usage {
        let raw_range = range.unwrap_or("7d");
        let range = parse_range(raw_range, now)?;
        let scanned = scan::scan(cfg, providers, range.since);
        // Token-only exports need neither the price cache nor a network request.
        let pricer = wants(Section::Cost)
            .then(|| Pricer::new(pricing::load_table(offline, false), &cfg.prices));
        let report = Report::new(&scanned.records, pricer.as_ref());
        let total = report.total();
        let mut by_provider = report.group_by(|r| r.provider.id().to_string());
        by_provider.sort_by(|a, b| a.key.cmp(&b.key));
        let by_model = report.models_by_provider();
        let by_time = report.daily_at(range.since, report::local_day(now));

        let breakdown = |usage: fn(&Group) -> Value| {
            json!({
                "total": usage(&total),
                "byProvider": by_provider.iter().map(|g| json!({ "provider": g.key, "usage": usage(g) })).collect::<Vec<_>>(),
                "byModel": by_model.iter().map(|(p, g)| json!({ "provider": p, "model": g.key, "usage": usage(g) })).collect::<Vec<_>>(),
                "byTime": by_time.iter().map(|g| json!({ "time": g.key, "usage": usage(g) })).collect::<Vec<_>>(),
            })
        };

        data["range"] = json!(raw_range.trim().to_lowercase());
        data["since"] = json!(range.since);
        data["interval"] = json!("day");
        if let Some(pricer) = pricer {
            data["priceSource"] = json!(pricer.table().source);
            data["cost"] = breakdown(cost);
        }
        if wants(Section::Tokens) {
            data["tokens"] = breakdown(tokens);
        }
    }
    if wants(Section::Limits) {
        data["limits"] = json!(limits::read_all(cfg, providers, offline));
    }

    let mut json = serde_json::to_vec_pretty(&data)?;
    json.push(b'\n');
    if let Some(path) = output {
        write_new(path, &json)?;
    } else {
        io::stdout().lock().write_all(&json)?;
    }
    Ok(())
}

fn cost(group: &Group) -> Value {
    json!({
        "costUsd": group.cost_usd,
        "premiumUsd": group.premium_usd,
        "cacheSavingsUsd": group.cache_savings_usd,
        "requests": group.requests,
        "unpricedRequests": group.unpriced_requests,
    })
}

fn tokens(group: &Group) -> Value {
    json!({
        "totalTokens": group.total_tokens,
        "tokens": group.tokens,
        "requests": group.requests,
    })
}

pub fn write_new(path: &Path, contents: &[u8]) -> Result<()> {
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .with_context(|| format!("creating {}", path.display()))?;
    if let Err(err) = file.write_all(contents) {
        drop(file);
        let _ = std::fs::remove_file(path);
        return Err(err).with_context(|| format!("writing {}", path.display()));
    }
    Ok(())
}
