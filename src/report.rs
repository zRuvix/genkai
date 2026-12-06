//! Aggregation and the views printed by each command.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::Hash;

use chrono::{DateTime, Local, NaiveDate, Utc};
use serde::Serialize;

use crate::limits::ProviderLimits;
use crate::model::{Provider, Totals, UsageRecord};
use crate::pricing::{Cost, CostSource, Pricer};
use crate::render::{self as r, Align, Table};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub key: String,
    pub providers: Vec<Provider>,
    pub tokens: Totals,
    pub total_tokens: u64,
    pub cost_usd: f64,
    pub premium_usd: f64,
    pub cache_savings_usd: f64,
    pub requests: u64,
    pub unpriced_requests: u64,
    pub sessions: usize,
    pub first: Option<DateTime<Utc>>,
    pub last: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<String>,
}

struct Acc {
    providers: HashSet<Provider>,
    tokens: Totals,
    cost: f64,
    premium: f64,
    savings: f64,
    requests: u64,
    unpriced: u64,
    sessions: HashSet<String>,
    first: Option<DateTime<Utc>>,
    last: Option<DateTime<Utc>>,
    project: Option<String>,
    models: HashMap<String, f64>,
}

impl Acc {
    fn new() -> Acc {
        Acc {
            providers: HashSet::new(),
            tokens: Totals::default(),
            cost: 0.0,
            premium: 0.0,
            savings: 0.0,
            requests: 0,
            unpriced: 0,
            sessions: HashSet::new(),
            first: None,
            last: None,
            project: None,
            models: HashMap::new(),
        }
    }

    fn add(&mut self, rec: &UsageRecord, cost: &Cost) {
        self.providers.insert(rec.provider);
        self.tokens.add(&rec.totals);
        self.cost += cost.usd;
        self.premium += cost.premium_usd;
        self.savings += cost.cache_savings_usd;
        self.requests += 1;
        if cost.source == CostSource::Unpriced {
            self.unpriced += 1;
        }
        if !rec.session_id.is_empty() {
            self.sessions.insert(rec.session_id.clone());
        }
        self.first = Some(self.first.map_or(rec.timestamp, |f| f.min(rec.timestamp)));
        self.last = Some(self.last.map_or(rec.timestamp, |l| l.max(rec.timestamp)));
        if self.project.is_none() {
            self.project = rec.project.clone();
        }
        *self.models.entry(rec.model.clone()).or_default() += cost.usd + 1e-12;
    }

    fn finish(self, key: String) -> Group {
        let mut providers: Vec<Provider> = self.providers.into_iter().collect();
        providers.sort();
        let mut models: Vec<(String, f64)> = self.models.into_iter().collect();
        models.sort_by(|a, b| b.1.total_cmp(&a.1));
        Group {
            key,
            providers,
            total_tokens: self.tokens.total(),
            tokens: self.tokens,
            cost_usd: self.cost,
            premium_usd: self.premium,
            cache_savings_usd: self.savings,
            requests: self.requests,
            unpriced_requests: self.unpriced,
            sessions: self.sessions.len(),
            first: self.first,
            last: self.last,
            project: self.project,
            models: models.into_iter().map(|(m, _)| m).collect(),
        }
    }
}

pub struct Report<'a> {
    pub records: &'a [UsageRecord],
    pub costs: Vec<Cost>,
}

impl<'a> Report<'a> {
    pub fn new(records: &'a [UsageRecord], pricer: Option<&Pricer>) -> Report<'a> {
        let costs = match pricer {
            Some(pricer) => records.iter().map(|r| pricer.price(r)).collect(),
            None => vec![Cost::unsplit(0.0, CostSource::Unpriced); records.len()],
        };
        Report { records, costs }
    }

    pub fn group_by(&self, key: impl Fn(&UsageRecord) -> String) -> Vec<Group> {
        self.accumulate_by(key)
            .into_iter()
            .map(|(key, acc)| acc.finish(key))
            .collect()
    }

    fn accumulate_by<K: Eq + Hash>(&self, key: impl Fn(&UsageRecord) -> K) -> HashMap<K, Acc> {
        let mut map = HashMap::new();
        for (rec, cost) in self.records.iter().zip(&self.costs) {
            map.entry(key(rec)).or_insert_with(Acc::new).add(rec, cost);
        }
        map
    }

    pub fn models_by_provider(&self) -> Vec<(Provider, Group)> {
        let mut groups: Vec<_> = self
            .accumulate_by(|r| (r.provider, r.model.clone()))
            .into_iter()
            .map(|((provider, model), acc)| (provider, acc.finish(model)))
            .collect();
        groups.sort_by(|(p, a), (q, b)| p.cmp(q).then_with(|| a.key.cmp(&b.key)));
        groups
    }

    pub fn sessions(&self) -> Vec<Group> {
        let mut groups = self.group_by(|r| format!("{}:{}", r.provider.id(), r.session_id));
        groups.sort_by(|a, b| b.last.cmp(&a.last).then_with(|| a.key.cmp(&b.key)));
        groups
    }

    pub fn total(&self) -> Group {
        let mut acc = Acc::new();
        for (rec, cost) in self.records.iter().zip(&self.costs) {
            acc.add(rec, cost);
        }
        acc.finish("total".into())
    }

    pub fn unpriced_models(&self) -> Vec<String> {
        let mut set: Vec<String> = self
            .records
            .iter()
            .zip(&self.costs)
            .filter(|(_, c)| c.source == CostSource::Unpriced)
            .map(|(r, _)| r.model.clone())
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        set.sort();
        set
    }

    pub fn daily(&self, since: Option<DateTime<Utc>>) -> Vec<Group> {
        self.daily_at(since, Local::now().date_naive())
    }

    pub fn daily_at(&self, since: Option<DateTime<Utc>>, today: NaiveDate) -> Vec<Group> {
        let mut by_day: BTreeMap<NaiveDate, Group> = self
            .group_by(|r| local_day(r.timestamp).to_string())
            .into_iter()
            .filter_map(|g| Some((g.key.parse().ok()?, g)))
            .collect();
        // Fill gaps so the timeline reads continuously.
        let start = since
            .map(local_day)
            .or_else(|| by_day.keys().next().copied());
        if let Some(start) = start {
            if (today - start).num_days() <= 120 {
                let mut d = start;
                while d <= today {
                    by_day
                        .entry(d)
                        .or_insert_with(|| Acc::new().finish(d.to_string()));
                    d = d.succ_opt().unwrap();
                }
            }
        }
        by_day.into_values().collect()
    }
}

pub fn local_day(t: DateTime<Utc>) -> NaiveDate {
    t.with_timezone(&Local).date_naive()
}

fn providers_label(ps: &[Provider]) -> String {
    ps.iter().map(|p| p.label()).collect::<Vec<_>>().join(", ")
}

fn token_cells(t: &Totals) -> Vec<String> {
    vec![
        r::tokens(t.input),
        r::tokens(t.cache_read),
        r::tokens(t.cache_write),
        r::tokens(t.output),
        r::tokens(t.total()),
    ]
}

fn cost_cell(g: &Group) -> String {
    let mut s = r::green(r::usd(g.cost_usd));
    if g.unpriced_requests > 0 && g.unpriced_requests == g.requests {
        s = r::dim("unpriced");
    } else if g.unpriced_requests > 0 {
        s.push_str(&r::yellow("*"));
    }
    s
}

const TOKEN_HEADERS: [(&str, Align); 5] = [
    ("INPUT", Align::Right),
    ("CACHE READ", Align::Right),
    ("CACHE WRITE", Align::Right),
    ("OUTPUT", Align::Right),
    ("TOTAL", Align::Right),
];

fn headers<'h>(lead: &[(&'h str, Align)], tail: &[(&'h str, Align)]) -> Vec<(&'h str, Align)> {
    let mut h = lead.to_vec();
    h.extend_from_slice(&TOKEN_HEADERS);
    h.extend_from_slice(tail);
    h
}

pub fn print_header(title: &str, range_label: &str, files: usize, records: usize) {
    println!();
    println!(
        "  {}  {}  {}",
        r::bold(r::magenta("限界 genkai")),
        r::bold(title),
        r::dim(format!(
            "· {range_label} · {} requests from {} files",
            r::int(records as u64),
            r::int(files as u64)
        ))
    );
}

pub fn print_overview(total: &Group) {
    let hit = total
        .tokens
        .cache_hit_rate()
        .map(|h| r::pct(h * 100.0))
        .unwrap_or_else(|| "–".into());
    println!();
    println!(
        "  {} {}    {} {}    {} {}    {} {}    {} {}",
        r::bold(r::green(r::usd(total.cost_usd))),
        r::dim("API-equivalent"),
        r::bold(r::tokens(total.total_tokens)),
        r::dim("tokens"),
        r::bold(r::int(total.sessions as u64)),
        r::dim("sessions"),
        r::bold(hit),
        r::dim("cache hit"),
        r::bold(r::usd(total.cache_savings_usd)),
        r::dim("saved by cache"),
    );
    if total.premium_usd > 0.005 {
        println!(
            "  {} {}",
            r::yellow(r::usd(total.premium_usd)),
            r::dim("of that is Fast/priority-tier premium")
        );
    }
}

pub fn print_providers(report: &Report) {
    let mut groups = report.group_by(|r| r.provider.label().to_string());
    groups.sort_by(|a, b| b.cost_usd.total_cmp(&a.cost_usd));
    let mut t = Table::new(&headers(
        &[("PROVIDER", Align::Left), ("REQS", Align::Right)],
        &[("COST", Align::Right)],
    ));
    for g in &groups {
        let mut row = vec![r::bold(&g.key), r::int(g.requests)];
        row.extend(token_cells(&g.tokens));
        row.push(cost_cell(g));
        t.row(row);
    }
    if groups.len() > 1 {
        let total = report.total();
        let mut row = vec!["Total".into(), r::int(total.requests)];
        row.extend(token_cells(&total.tokens));
        row.push(r::usd(total.cost_usd));
        t.footer(row);
    }
    t.print();
}

pub fn print_models(report: &Report, limit: Option<usize>) {
    let mut groups = report.group_by(|r| r.model.clone());
    groups.sort_by(|a, b| {
        b.cost_usd
            .total_cmp(&a.cost_usd)
            .then(b.total_tokens.cmp(&a.total_tokens))
    });
    let total_cost: f64 = groups.iter().map(|g| g.cost_usd).sum();
    let shown = limit.unwrap_or(usize::MAX);
    let mut t = Table::new(&headers(
        &[
            ("MODEL", Align::Left),
            ("PROVIDER", Align::Left),
            ("REQS", Align::Right),
        ],
        &[("COST", Align::Right), ("SHARE", Align::Left)],
    ));
    for g in groups.iter().take(shown) {
        let share = if total_cost > 0.0 {
            g.cost_usd / total_cost
        } else {
            0.0
        };
        let mut row = vec![
            r::truncate(&g.key, 34),
            r::dim(providers_label(&g.providers)),
            r::int(g.requests),
        ];
        row.extend(token_cells(&g.tokens));
        row.push(cost_cell(g));
        row.push(format!(
            "{} {}",
            r::share_bar(share, 1.0, 10),
            r::dim(r::pct(share * 100.0))
        ));
        t.row(row);
    }
    t.print();
    if groups.len() > shown {
        println!(
            "  {}",
            r::dim(format!("… {} more (genkai models)", groups.len() - shown))
        );
    }
}

pub fn print_daily(report: &Report, since: Option<DateTime<Utc>>) {
    let days = report.daily(since);
    let max = days.iter().map(|g| g.cost_usd).fold(0.0, f64::max);
    let mut t = Table::new(&headers(
        &[("DATE", Align::Left), ("REQS", Align::Right)],
        &[("COST", Align::Right), ("", Align::Left)],
    ));
    for g in &days {
        let date: NaiveDate = g.key.parse().unwrap_or_default();
        let label = format!("{} {}", date.format("%a"), date.format("%Y-%m-%d"));
        let mut row = vec![
            if g.requests == 0 {
                r::dim(label)
            } else {
                label
            },
            r::int(g.requests),
        ];
        row.extend(token_cells(&g.tokens));
        row.push(if g.requests == 0 {
            r::dim("–")
        } else {
            cost_cell(g)
        });
        row.push(r::share_bar(g.cost_usd, max, 24));
        t.row(row);
    }
    let total = report.total();
    let mut row = vec!["Total".into(), r::int(total.requests)];
    row.extend(token_cells(&total.tokens));
    row.push(r::usd(total.cost_usd));
    row.push(String::new());
    t.footer(row);
    t.print();
}

pub fn print_trend(report: &Report, since: Option<DateTime<Utc>>) {
    let days = report.daily(since);
    if days.len() < 2 {
        return;
    }
    let values: Vec<f64> = days.iter().map(|g| g.cost_usd).collect();
    let tail = &values[values.len().saturating_sub(60)..];
    let avg = values.iter().sum::<f64>() / values.len() as f64;
    let peak = days
        .iter()
        .max_by(|a, b| a.cost_usd.total_cmp(&b.cost_usd))
        .unwrap();
    println!(
        "  {}  {}  {}",
        r::blue(r::sparkline(tail)),
        r::dim(format!("avg {}/day", r::usd(avg))),
        r::dim(format!("peak {} on {}", r::usd(peak.cost_usd), peak.key)),
    );
}

pub fn print_sessions(report: &Report, limit: usize) {
    let groups = report.sessions();
    let mut t = Table::new(&[
        ("LAST ACTIVE", Align::Left),
        ("PROVIDER", Align::Left),
        ("PROJECT", Align::Left),
        ("MODEL", Align::Left),
        ("REQS", Align::Right),
        ("TOKENS", Align::Right),
        ("CACHE HIT", Align::Right),
        ("COST", Align::Right),
    ]);
    for g in groups.iter().take(limit) {
        let last = g
            .last
            .map(|l| l.with_timezone(&Local).format("%m-%d %H:%M").to_string())
            .unwrap_or_default();
        let project = g
            .project
            .as_deref()
            .map(r::project_name)
            .unwrap_or_else(|| "–".into());
        let mut model = g.models.first().cloned().unwrap_or_default();
        if g.models.len() > 1 {
            model = format!("{model} +{}", g.models.len() - 1);
        }
        t.row(vec![
            last,
            r::dim(providers_label(&g.providers)),
            r::truncate(&project, 28),
            r::truncate(&model, 32),
            r::int(g.requests),
            r::tokens(g.total_tokens),
            g.tokens
                .cache_hit_rate()
                .map(|h| r::pct(h * 100.0))
                .unwrap_or_else(|| "–".into()),
            cost_cell(g),
        ]);
    }
    t.print();
    if groups.len() > limit {
        println!(
            "  {}",
            r::dim(format!(
                "… {} more sessions (use -n to show more)",
                groups.len() - limit
            ))
        );
    }
}

pub fn print_limits(all: &[ProviderLimits]) {
    for (i, p) in all.iter().enumerate() {
        if i > 0 {
            println!();
        }
        let plan = p
            .plan
            .as_deref()
            .map(|s| format!(" · {} plan", s))
            .unwrap_or_default();
        let checked = p
            .checked_at
            .map(|c| format!(" · {}", r::ago(c)))
            .unwrap_or_default();
        println!(
            "  {}{}",
            r::bold(p.provider.label()),
            r::dim(format!("{plan}{checked}"))
        );
        if let Some(err) = &p.error {
            println!("    {}", r::yellow(err));
            continue;
        }
        let label_w = p
            .windows
            .iter()
            .map(|w| w.label.chars().count())
            .max()
            .unwrap_or(0);
        for w in &p.windows {
            let reset = match (w.reset_since_snapshot, w.resets_at) {
                (true, _) => r::green("reset since this snapshot"),
                (false, Some(at)) => r::dim(format!(
                    "resets {} ({})",
                    r::until(at),
                    at.with_timezone(&Local).format("%a %H:%M")
                )),
                (false, None) => String::new(),
            };
            let percent = format!("{:>4}", r::pct(w.used_percent));
            let percent = if w.used_percent >= 80.0 {
                r::red(percent)
            } else {
                r::bold(percent)
            };
            println!(
                "    {:<lw$}  {}  {}  {}",
                w.label,
                r::bar(w.used_percent, 28),
                percent,
                reset,
                lw = label_w
            );
        }
        for note in &p.notes {
            println!("    {}", r::dim(note));
        }
        if p.provider == Provider::Codex && p.error.is_none() {
            println!("    {}", r::dim(format!("from {}", p.source)));
        }
    }
}

pub fn print_unpriced(report: &Report) {
    let models = report.unpriced_models();
    if models.is_empty() {
        return;
    }
    println!();
    println!(
        "  {} {} {}",
        r::yellow("*"),
        r::dim("no price for:"),
        r::yellow(models.join(", "))
    );
    println!(
        "    {}",
        r::dim("add one under \"prices\" in the config file (see `genkai paths`)")
    );
}
