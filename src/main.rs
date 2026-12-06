mod app;
mod config;
mod dashboard;
mod export;
mod limits;
mod limits_extra;
mod model;
mod pricing;
mod providers;
mod render;
mod report;
mod scan;

use std::io::IsTerminal;

use anyhow::{bail, Context, Result};
use chrono::{DateTime, Duration, Local, TimeZone, Utc};
use clap::{Parser, Subcommand};
use serde_json::json;

use model::Provider;
use pricing::Pricer;
use render as r;
use report::Report;

/// Token usage, API-equivalent costs and subscription limits for AI coding agents.
///
/// Reads local history from Claude Code, Codex, Grok Build, OpenCode, Antigravity, Pi and Muse Code.
/// Costs are what the same tokens would cost at API list prices, not your subscription bill.
#[derive(Parser)]
#[command(name = "genkai", version, about, long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,

    /// Time range: today, 24h, 7d, 30d, 90d, 4w, 3m, all
    #[arg(short, long, global = true)]
    range: Option<String>,

    /// Only these providers (repeatable)
    #[arg(short, long, global = true, value_enum)]
    provider: Vec<Provider>,

    /// Print JSON instead of tables
    #[arg(long, global = true)]
    json: bool,

    /// No network: cached prices only, skip the Claude limits check
    #[arg(long, global = true)]
    offline: bool,

    /// Disable colors (also honors NO_COLOR)
    #[arg(long, global = true)]
    no_color: bool,
}

#[derive(Subcommand)]
enum Command {
    /// Overview: cost, tokens, providers, top models, trend and limits (default, 7d)
    Summary,
    /// Usage per day (default 30d)
    Daily,
    /// Usage per model (default 30d)
    Models,
    /// Recent sessions (default 7d)
    Sessions {
        /// How many sessions to show
        #[arg(short = 'n', long, default_value_t = 20)]
        limit: usize,
    },
    /// Subscription limits: 5-hour and weekly windows
    Limits,
    /// Show model prices in use (USD per million tokens)
    Prices {
        /// Only models whose id contains this text
        filter: Option<String>,
        /// Download a fresh LiteLLM price table now
        #[arg(long)]
        refresh: bool,
    },
    /// Export cost, tokens, or subscription limits as JSON
    Export {
        /// Section to export (defaults to all)
        #[arg(value_enum)]
        section: Option<export::Section>,
        /// Export a comma-separated selection of sections
        #[arg(long, value_enum, value_delimiter = ',', conflicts_with = "section")]
        include: Vec<export::Section>,
        /// Write to a new file instead of standard output
        #[arg(short, long, value_name = "FILE")]
        output: Option<std::path::PathBuf>,
    },
    /// Open the usage panel in a desktop window (needs the `app` feature)
    App {
        /// Instead of opening a window, write a self-contained HTML snapshot to this file
        #[arg(long, value_name = "FILE")]
        html: Option<std::path::PathBuf>,
        /// Days of history to load
        #[arg(long, default_value_t = 90, value_parser = clap::value_parser!(i64).range(0..))]
        days: i64,
    },
    /// Show where genkai reads data, config and price cache
    Paths,
}

struct Range {
    since: Option<DateTime<Utc>>,
    label: String,
}

fn parse_range(raw: &str, now: DateTime<Utc>) -> Result<Range> {
    let s = raw.trim().to_lowercase();
    if s == "all" {
        return Ok(Range {
            since: None,
            label: "all time".into(),
        });
    }
    if s == "today" {
        let midnight = now
            .with_timezone(&Local)
            .date_naive()
            .and_hms_opt(0, 0, 0)
            .unwrap();
        let since = Local
            .from_local_datetime(&midnight)
            .earliest()
            .map(|d| d.with_timezone(&Utc));
        return Ok(Range {
            since,
            label: "today".into(),
        });
    }
    let split = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    let (num, unit) = s.split_at(split);
    let Ok(n) = num.parse::<i64>() else {
        bail!("invalid range {raw:?}: use e.g. today, 24h, 7d, 30d, 4w, 3m or all");
    };
    let (duration, word) = match unit {
        "h" => (Duration::try_hours(n), "hours"),
        "d" | "" => (Duration::try_days(n), "days"),
        "w" => (Duration::try_weeks(n), "weeks"),
        "m" => (n.checked_mul(30).and_then(Duration::try_days), "months"),
        _ => bail!("invalid range unit in {raw:?}: use h, d, w or m"),
    };
    let label = if n == 1 {
        format!("last {}", word.trim_end_matches('s'))
    } else {
        format!("last {n} {word}")
    };
    let since = duration
        .and_then(|d| now.checked_sub_signed(d))
        .with_context(|| format!("range {raw:?} is outside the supported date range"))?;
    Ok(Range {
        since: Some(since),
        label,
    })
}

fn main() {
    if let Err(err) = run() {
        eprintln!("genkai: {err:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    #[cfg(windows)]
    let ansi_ok = enable_ansi_support::enable_ansi_support().is_ok();
    #[cfg(not(windows))]
    let ansi_ok = true;
    let color = ansi_ok
        && !cli.no_color
        && !cli.json
        && std::env::var_os("NO_COLOR").is_none()
        && std::io::stdout().is_terminal();
    r::set_color(color);

    let cfg = config::load()?;
    let providers: Vec<Provider> = if cli.provider.is_empty() {
        Provider::ALL.to_vec()
    } else {
        let mut seen = std::collections::HashSet::new();
        cli.provider
            .into_iter()
            .filter(|p| seen.insert(*p))
            .collect()
    };
    let command = cli.command.unwrap_or(Command::Summary);

    match command {
        Command::App { html, days } => {
            dashboard::history_start(Utc::now(), days)?;
            if let Some(path) = html {
                app::write_snapshot(&cfg, &providers, cli.offline, days, &path)?;
                println!("Wrote {}", path.display());
                Ok(())
            } else {
                app::open_window(cfg, providers, cli.offline, days)
            }
        }
        Command::Paths => {
            print_paths(&cfg);
            Ok(())
        }
        Command::Limits => {
            let all = limits::read_all(&cfg, &providers, cli.offline);
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&all)?);
            } else {
                println!();
                println!(
                    "  {}  {}",
                    r::bold(r::magenta("限界 genkai")),
                    r::bold("subscription limits")
                );
                println!();
                limits_print(&all);
            }
            Ok(())
        }
        Command::Prices { filter, refresh } => {
            let pricer = Pricer::new(pricing::load_table(cli.offline, refresh), &cfg.prices);
            print_prices(&pricer, filter.as_deref(), cli.json)
        }
        Command::Export {
            section,
            mut include,
            output,
        } => {
            if include.is_empty() {
                include.push(section.unwrap_or(export::Section::All));
            }
            export::run(
                &cfg,
                &providers,
                cli.offline,
                cli.range.as_deref(),
                &include,
                output.as_deref(),
            )
        }
        Command::Summary | Command::Daily | Command::Models | Command::Sessions { .. } => {
            let default_range = match command {
                Command::Daily | Command::Models => "30d",
                _ => "7d",
            };
            let range = parse_range(cli.range.as_deref().unwrap_or(default_range), Utc::now())?;
            let scanned = scan::scan(&cfg, &providers, range.since);
            let pricer = Pricer::new(pricing::load_table(cli.offline, false), &cfg.prices);
            let report = Report::new(&scanned.records, Some(&pricer));

            if cli.json {
                let body = match &command {
                    Command::Summary => {
                        let limits = limits::read_all(&cfg, &providers, cli.offline);
                        json!({
                            "range": range.label,
                            "since": range.since,
                            "total": report.total(),
                            "providers": report.group_by(|r| r.provider.id().to_string()),
                            "models": report.group_by(|r| r.model.clone()),
                            "limits": limits,
                            "unpricedModels": report.unpriced_models(),
                            "priceSource": pricer.table().source,
                        })
                    }
                    Command::Daily => {
                        json!({ "range": range.label, "days": report.daily(range.since) })
                    }
                    Command::Models => {
                        json!({ "range": range.label, "models": report.group_by(|r| r.model.clone()) })
                    }
                    Command::Sessions { limit } => json!({
                        "range": range.label,
                        "sessions": report.sessions().into_iter().take(*limit).collect::<Vec<_>>(),
                    }),
                    _ => unreachable!(),
                };
                println!("{}", serde_json::to_string_pretty(&body)?);
                return Ok(());
            }

            let title = match command {
                Command::Summary => "usage summary",
                Command::Daily => "daily usage",
                Command::Models => "usage by model",
                _ => "sessions",
            };
            report::print_header(
                title,
                &range.label,
                scanned.files_scanned,
                scanned.records.len(),
            );
            if scanned.records.is_empty() {
                println!();
                if scanned.sources.is_empty() {
                    println!("  {}", r::yellow("No Claude Code or Codex history folders found. Run `genkai paths` to see where genkai looks."));
                } else {
                    println!(
                        "  {}",
                        r::dim("No usage in this range. Try --range 30d or --range all.")
                    );
                }
                if matches!(command, Command::Summary) {
                    r::section("limits");
                    limits_print(&limits::read_all(&cfg, &providers, cli.offline));
                }
                println!();
                return Ok(());
            }

            match command {
                Command::Summary => {
                    let total = report.total();
                    report::print_overview(&total);
                    r::section("providers");
                    report::print_providers(&report);
                    r::section("top models");
                    report::print_models(&report, Some(6));
                    r::section("daily cost");
                    report::print_trend(&report, range.since);
                    r::section("limits");
                    limits_print(&limits::read_all(&cfg, &providers, cli.offline));
                }
                Command::Daily => {
                    println!();
                    report::print_daily(&report, range.since);
                }
                Command::Models => {
                    println!();
                    report::print_models(&report, None);
                }
                Command::Sessions { limit } => {
                    println!();
                    report::print_sessions(&report, limit);
                }
                _ => unreachable!(),
            }
            report::print_unpriced(&report);
            println!();
            println!(
                "  {}",
                r::dim(format!(
                    "prices: {} · costs are API-equivalent, not your subscription bill",
                    pricer.table().source
                ))
            );
            println!();
            Ok(())
        }
    }
}

fn limits_print(all: &[limits::ProviderLimits]) {
    report::print_limits(all);
    println!();
}

fn print_paths(cfg: &config::Config) {
    println!();
    println!(
        "  {}  {}",
        r::bold(r::magenta("限界 genkai")),
        r::bold("paths")
    );
    for provider in Provider::ALL {
        r::section(provider.label());
        let dirs = scan::source_dirs(cfg, provider);
        if dirs.is_empty() {
            println!("  {}", r::dim("no history folder found"));
        }
        for d in dirs {
            println!("  {}", d.display());
        }
    }
    r::section("config");
    match config::config_path() {
        Some(p) => println!(
            "  {} {}",
            p.display(),
            r::dim(if p.exists() {
                "(found)"
            } else {
                "(not created)"
            })
        ),
        None => println!("  {}", r::dim("unknown")),
    }
    r::section("price cache");
    match config::cache_dir() {
        Some(p) => println!("  {}", p.join("litellm-prices.json").display()),
        None => println!("  {}", r::dim("unknown")),
    }
    println!();
    println!("  {}", r::dim("Override with CLAUDE_CONFIG_DIR, CODEX_HOME, GENKAI_CONFIG, or claudeDirs/codexDirs in the config."));
    println!();
}

fn print_prices(pricer: &Pricer, filter: Option<&str>, as_json: bool) -> Result<()> {
    let filter = filter.map(|f| f.to_lowercase());
    let mut rows: Vec<_> = pricer
        .price_list()
        .filter(|(model, _)| {
            filter
                .as_ref()
                .is_none_or(|f| model.to_lowercase().contains(f))
        })
        .map(|(model, rates)| (model, rates.scale(1_000_000.0)))
        .collect();
    rows.sort_by(|a, b| a.0.cmp(b.0));
    if as_json {
        let map: serde_json::Map<String, serde_json::Value> = rows
            .iter()
            .map(|(k, v)| Ok((k.to_string(), serde_json::to_value(v)?)))
            .collect::<serde_json::Result<_>>()?;
        println!(
            "{}",
            serde_json::to_string_pretty(
                &json!({ "source": pricer.table().source, "unit": "USD per million tokens", "models": map })
            )?
        );
        return Ok(());
    }
    let m = |v: f64| {
        format!("{v:.3}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    };
    println!();
    println!(
        "  {}  {}  {}",
        r::bold(r::magenta("限界 genkai")),
        r::bold("model prices"),
        r::dim(format!(
            "· USD per 1M tokens · {} ({} models)",
            pricer.table().source,
            pricer.table().len()
        ))
    );
    println!();
    let mut t = r::Table::new(&[
        ("MODEL", r::Align::Left),
        ("INPUT", r::Align::Right),
        ("OUTPUT", r::Align::Right),
        ("CACHE READ", r::Align::Right),
        ("CACHE WRITE", r::Align::Right),
    ]);
    let total = rows.len();
    for (k, v) in rows
        .into_iter()
        .take(if filter.is_some() { 400 } else { 60 })
    {
        t.row(vec![
            k.to_string(),
            m(v.input),
            m(v.output),
            m(v.cache_read),
            m(v.cache_write),
        ]);
    }
    t.print();
    if filter.is_none() && total > 60 {
        println!(
            "  {}",
            r::dim(format!(
                "… {} more; pass a filter, e.g. `genkai prices claude`",
                total - 60
            ))
        );
    }
    println!();
    Ok(())
}
