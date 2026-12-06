//! API-equivalent pricing from LiteLLM's public price table
//! (cached for a day), with a small built-in fallback when offline.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::config::{cache_dir, PriceOverride};
use crate::model::{Speed, Totals, UsageRecord};

const LITELLM_URL: &str =
    "https://raw.githubusercontent.com/BerriAI/litellm/main/model_prices_and_context_window.json";
const CACHE_TTL: Duration = Duration::from_secs(24 * 60 * 60);

/// USD per token.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rates {
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    pub cache_write: f64,
    pub cache_write_1h: f64,
}

impl Rates {
    pub fn scale(self, k: f64) -> Rates {
        Rates {
            input: self.input * k,
            output: self.output * k,
            cache_read: self.cache_read * k,
            cache_write: self.cache_write * k,
            cache_write_1h: self.cache_write_1h * k,
        }
    }
}

#[derive(Clone, Debug)]
struct SpeedRates {
    standard: Rates,
    fast: Option<Rates>,
    ultrafast: Option<Rates>,
}

#[derive(Clone, Debug)]
pub struct ModelRate {
    base: SpeedRates,
    /// A request whose prompt exceeds the threshold bills every token at that tier. Sorted desc.
    tiers: Vec<(u64, SpeedRates)>,
}

impl ModelRate {
    pub fn standard(&self) -> Rates {
        self.base.standard
    }

    fn at(&self, speed: Speed, prompt_tokens: u64) -> Rates {
        let tier = self
            .tiers
            .iter()
            .find(|(t, _)| prompt_tokens > *t)
            .map(|(_, r)| r);
        let pick = |r: &SpeedRates| match speed {
            Speed::Standard => Some(r.standard),
            Speed::Fast => r.fast,
            Speed::Ultrafast => r.ultrafast,
        };
        tier.and_then(pick)
            .or_else(|| pick(&self.base))
            .or(tier.map(|t| t.standard))
            .unwrap_or(self.base.standard)
    }
}

fn num(e: &Map<String, Value>, key: &str) -> Option<f64> {
    e.get(key).and_then(Value::as_f64).filter(|n| n.is_finite())
}

// Missing cache rates follow the standard rates' ratio to input, else input pricing.
fn read_rates(
    e: &Map<String, Value>,
    suffix: &str,
    standard: Option<&Rates>,
    output_fallback: Option<f64>,
) -> Option<Rates> {
    let input = num(e, &format!("input_cost_per_token{suffix}"))?;
    let output = num(e, &format!("output_cost_per_token{suffix}")).or(output_fallback)?;
    let cache = |name: &str, pick: fn(&Rates) -> f64, fallback: f64| {
        num(e, &format!("{name}{suffix}")).unwrap_or_else(|| match standard {
            Some(s) if s.input > 0.0 => pick(s) / s.input * input,
            _ => fallback,
        })
    };
    let cache_write = cache("cache_creation_input_token_cost", |r| r.cache_write, input);
    Some(Rates {
        input,
        output,
        cache_read: cache("cache_read_input_token_cost", |r| r.cache_read, input),
        cache_write,
        cache_write_1h: cache(
            "cache_creation_input_token_cost_above_1hr",
            |r| r.cache_write_1h,
            cache_write,
        ),
    })
}

fn read_speed_rates(e: &Map<String, Value>, standard: Rates, suffix: &str) -> SpeedRates {
    let fast_multiple = e
        .get("provider_specific_entry")
        .and_then(|p| p.get("fast"))
        .and_then(Value::as_f64)
        .filter(|m| m.is_finite() && *m > 0.0);
    SpeedRates {
        standard,
        fast: match fast_multiple {
            Some(m) => Some(standard.scale(m)),
            None => read_rates(e, &format!("{suffix}_priority"), Some(&standard), None),
        },
        ultrafast: read_rates(e, &format!("{suffix}_ultrafast"), Some(&standard), None),
    }
}

fn read_tiers(e: &Map<String, Value>, base: &Rates) -> Vec<(u64, SpeedRates)> {
    let mut thresholds: Vec<u64> = e
        .keys()
        .filter_map(|k| {
            let rest = k.strip_prefix("input_cost_per_token_above_")?;
            let n = rest.split("k_tokens").next()?;
            n.parse::<u64>().ok()
        })
        .collect();
    thresholds.sort_unstable();
    thresholds.dedup();
    let mut tiers: Vec<(u64, SpeedRates)> = thresholds
        .into_iter()
        .map(|t| {
            let suffix = format!("_above_{t}k_tokens");
            let standard = read_rates(e, &suffix, Some(base), Some(base.output)).unwrap_or(*base);
            (t * 1000, read_speed_rates(e, standard, &suffix))
        })
        .collect();
    tiers.sort_by_key(|t| std::cmp::Reverse(t.0));
    tiers
}

const FIRST_PARTY: &[&str] = &[
    "anthropic",
    "openai",
    "gemini",
    "xai",
    "deepseek",
    "mistral",
    "meta",
];
const UNPRICEABLE: &[&str] = &[
    "<synthetic>",
    "synthetic",
    "opus",
    "sonnet",
    "haiku",
    "fable",
];

pub struct RateTable {
    rates: HashMap<String, ModelRate>,
    pub source: String,
}

impl RateTable {
    pub fn parse(document: &Value, source: String, age: Option<Duration>) -> RateTable {
        let mut rates = HashMap::new();
        if let Some(obj) = document.as_object() {
            for (name, entry) in obj {
                let Some(e) = entry.as_object() else { continue };
                let Some(standard) = read_rates(e, "", None, None) else {
                    continue;
                };
                let key = name.trim().to_lowercase();
                if key.is_empty() {
                    continue;
                }
                rates.insert(
                    key,
                    ModelRate {
                        base: read_speed_rates(e, standard, ""),
                        tiers: read_tiers(e, &standard),
                    },
                );
            }
        }
        // Bare aliases ("openai/gpt-x" → "gpt-x"); the model maker's own price wins.
        let mut aliases: HashMap<String, (ModelRate, bool)> = HashMap::new();
        for (key, rate) in &rates {
            let (alias, first_party) = match key.find('/') {
                Some(slash) => (
                    key[key.rfind('/').unwrap() + 1..].to_string(),
                    FIRST_PARTY.contains(&&key[..slash]),
                ),
                None => match key.strip_prefix("anthropic.") {
                    Some(rest) => (rest.to_string(), false),
                    None => continue,
                },
            };
            if alias.is_empty() || rates.contains_key(&alias) {
                continue;
            }
            match aliases.get(&alias) {
                Some((_, held_first_party)) if *held_first_party || !first_party => {}
                _ => {
                    aliases.insert(alias, (rate.clone(), first_party));
                }
            }
        }
        rates.extend(aliases.into_iter().map(|(k, (r, _))| (k, r)));
        let source = match age {
            Some(a) if a.as_secs() >= 3600 => format!("{source}, {}h old", a.as_secs() / 3600),
            _ => source,
        };
        RateTable { rates, source }
    }

    pub fn len(&self) -> usize {
        self.rates.len()
    }

    pub fn lookup(&self, model: &str) -> Option<&ModelRate> {
        let mut key = model.trim().to_lowercase();
        // Claude's bracketed context variants, e.g. "claude-sonnet-4-5[1m]".
        if let Some(b) = key.find('[') {
            key.truncate(b);
        }
        let bare = key.rsplit('/').next().unwrap_or(&key).to_string();
        if bare.is_empty() || UNPRICEABLE.contains(&bare.as_str()) {
            return None;
        }
        if let Some(r) = self.rates.get(&key).or_else(|| self.rates.get(&bare)) {
            return Some(r);
        }
        // Dated snapshot ids: "claude-x-20250101" → "claude-x".
        if let Some((head, tail)) = bare.rsplit_once('-') {
            if tail.len() == 8 && tail.chars().all(|c| c.is_ascii_digit()) {
                if let Some(r) = self.rates.get(head) {
                    return Some(r);
                }
            }
        }
        // Effort/variant suffixes: "gpt-5.1-codex-max-high" → longest listed prefix.
        let mut cut = bare.as_str();
        while let Some((head, _)) = cut.rsplit_once('-') {
            if let Some(r) = self.rates.get(head) {
                return Some(r);
            }
            cut = head;
        }
        None
    }

    pub fn entries(&self) -> impl Iterator<Item = (&String, &ModelRate)> {
        self.rates.iter()
    }
}

fn cache_file() -> Option<PathBuf> {
    cache_dir().map(|d| d.join("litellm-prices.json"))
}

fn fetch() -> Result<Value> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(15))
        .build();
    let value: Value = agent
        .get(LITELLM_URL)
        .set("User-Agent", concat!("genkai/", env!("CARGO_PKG_VERSION")))
        .call()
        .context("downloading LiteLLM price table")?
        .into_json()
        .context("parsing LiteLLM price table")?;
    Ok(value)
}

/// Fresh cache → cache; else download (unless offline); else stale cache; else built-in table.
pub fn load_table(offline: bool, force_refresh: bool) -> RateTable {
    let path = cache_file();
    let cached = path.as_ref().and_then(|p| {
        let age = std::fs::metadata(p).ok()?.modified().ok()?;
        let age = SystemTime::now().duration_since(age).unwrap_or_default();
        let value: Value = serde_json::from_slice(&std::fs::read(p).ok()?).ok()?;
        Some((value, age))
    });

    if let Some((value, age)) = &cached {
        if (offline || age < &CACHE_TTL) && !force_refresh {
            return RateTable::parse(value, "LiteLLM (cached)".into(), Some(*age));
        }
    }
    if !offline {
        match fetch() {
            Ok(value) => {
                if let Some(p) = &path {
                    let _ = std::fs::create_dir_all(p.parent().unwrap());
                    let _ = std::fs::write(p, serde_json::to_vec(&value).unwrap_or_default());
                }
                return RateTable::parse(
                    &value,
                    "LiteLLM (just downloaded)".into(),
                    Some(Duration::ZERO),
                );
            }
            Err(err) => eprintln!(
                "genkai: could not refresh prices ({err:#}); using {}",
                if cached.is_some() {
                    "cached table"
                } else {
                    "built-in table"
                }
            ),
        }
    }
    if let Some((value, age)) = cached {
        return RateTable::parse(&value, "LiteLLM (cached, stale)".into(), Some(age));
    }
    let builtin: Value =
        serde_json::from_str(BUILTIN_PRICES).expect("built-in prices are valid JSON");
    RateTable::parse(&builtin, "built-in fallback (may be outdated)".into(), None)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CostSource {
    ModelPriced,
    ProviderReported,
    Unpriced,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cost {
    pub usd: f64,
    pub source: CostSource,
    /// Fast / ultrafast surcharge over standard pricing.
    pub premium_usd: f64,
    /// What cached reads saved versus paying full input price.
    pub cache_savings_usd: f64,
    /// Split of `usd` into input, cache read, cache write, output.
    /// Zero when the cost is a provider-reported total that cannot be split.
    pub by_type: [f64; 4],
}

impl Cost {
    pub(crate) fn unsplit(usd: f64, source: CostSource) -> Cost {
        Cost {
            usd,
            source,
            premium_usd: 0.0,
            cache_savings_usd: 0.0,
            by_type: [0.0; 4],
        }
    }

    /// The part of `usd` that is not split by token type.
    pub fn other_usd(&self) -> f64 {
        (self.usd - self.by_type.iter().sum::<f64>()).max(0.0)
    }
}

pub struct Pricer {
    table: RateTable,
    overrides: HashMap<String, ModelRate>,
    memo: RefCell<HashMap<String, Option<ModelRate>>>,
}

impl Pricer {
    pub fn new(table: RateTable, overrides: &HashMap<String, PriceOverride>) -> Pricer {
        let overrides = overrides
            .iter()
            .map(|(model, p)| {
                let m = 1_000_000.0;
                let cache_write = p.cache_write.unwrap_or(p.input) / m;
                let standard = Rates {
                    input: p.input / m,
                    output: p.output / m,
                    cache_read: p.cache_read.unwrap_or(p.input) / m,
                    cache_write,
                    cache_write_1h: cache_write,
                };
                let rate = ModelRate {
                    base: SpeedRates {
                        standard,
                        fast: None,
                        ultrafast: None,
                    },
                    tiers: vec![],
                };
                (model.trim().to_string(), rate)
            })
            .collect();
        Pricer {
            table,
            overrides,
            memo: RefCell::new(HashMap::new()),
        }
    }

    pub fn table(&self) -> &RateTable {
        &self.table
    }

    pub fn price_list(&self) -> impl Iterator<Item = (&str, Rates)> {
        self.table
            .entries()
            .filter(|(model, _)| {
                let region_prefixed = model.split_once('.').is_some_and(|(head, _)| {
                    head.chars().all(|c| c.is_ascii_alphabetic() || c == '-')
                });
                !model.contains('/') && !region_prefixed && !self.overrides.contains_key(*model)
            })
            .chain(self.overrides.iter())
            .map(|(model, rate)| (model.as_str(), rate.standard()))
    }

    pub fn rate_for(&self, model: &str) -> Option<ModelRate> {
        if let Some(r) = self.overrides.get(model.trim()) {
            return Some(r.clone());
        }
        self.memo
            .borrow_mut()
            .entry(model.to_string())
            .or_insert_with(|| self.table.lookup(model).cloned())
            .clone()
    }

    pub fn price(&self, r: &UsageRecord) -> Cost {
        let rate = self.rate_for(&r.model);
        let overridden = self.overrides.contains_key(r.model.trim());
        let reported = r.reported_cost.filter(|_| !overridden);
        let Some(rate) = rate else {
            return match reported {
                Some(usd) => Cost::unsplit(usd, CostSource::ProviderReported),
                None => Cost::unsplit(0.0, CostSource::Unpriced),
            };
        };
        let list = |speed: Speed| {
            cost_by_type(
                &r.totals,
                r.cache_write_1h,
                rate.at(speed, r.totals.prompt()),
            )
        };
        let by_type = list(r.speed);
        let list_usd: f64 = by_type.iter().sum();
        let premium = if r.speed == Speed::Standard {
            0.0
        } else {
            list_usd - list(Speed::Standard).iter().sum::<f64>()
        };
        let rates = rate.at(r.speed, r.totals.prompt());
        let savings = r.totals.cache_read as f64 * (rates.input - rates.cache_read);
        match reported {
            Some(usd) if list_usd > 0.0 => {
                let k = usd / list_usd;
                Cost {
                    usd,
                    source: CostSource::ProviderReported,
                    premium_usd: premium * k,
                    cache_savings_usd: savings,
                    by_type: by_type.map(|c| c * k),
                }
            }
            Some(usd) => Cost {
                cache_savings_usd: savings,
                ..Cost::unsplit(usd, CostSource::ProviderReported)
            },
            None => Cost {
                usd: list_usd,
                source: CostSource::ModelPriced,
                premium_usd: premium,
                cache_savings_usd: savings,
                by_type,
            },
        }
    }
}

fn cost_by_type(t: &Totals, cache_write_1h: u64, r: Rates) -> [f64; 4] {
    let one_hour = cache_write_1h.min(t.cache_write);
    [
        t.input as f64 * r.input,
        t.cache_read as f64 * r.cache_read,
        (t.cache_write - one_hour) as f64 * r.cache_write + one_hour as f64 * r.cache_write_1h,
        t.output as f64 * r.output,
    ]
}

/// Used only when LiteLLM was never downloaded. Same shape as LiteLLM's table.
const BUILTIN_PRICES: &str = r#"{
  "claude-opus-4-5": {"input_cost_per_token": 5e-6, "output_cost_per_token": 2.5e-5, "cache_read_input_token_cost": 5e-7, "cache_creation_input_token_cost": 6.25e-6, "cache_creation_input_token_cost_above_1hr": 1e-5},
  "claude-opus-4-1": {"input_cost_per_token": 1.5e-5, "output_cost_per_token": 7.5e-5, "cache_read_input_token_cost": 1.5e-6, "cache_creation_input_token_cost": 1.875e-5, "cache_creation_input_token_cost_above_1hr": 3e-5},
  "claude-opus-4": {"input_cost_per_token": 1.5e-5, "output_cost_per_token": 7.5e-5, "cache_read_input_token_cost": 1.5e-6, "cache_creation_input_token_cost": 1.875e-5, "cache_creation_input_token_cost_above_1hr": 3e-5},
  "claude-sonnet-4-5": {"input_cost_per_token": 3e-6, "output_cost_per_token": 1.5e-5, "cache_read_input_token_cost": 3e-7, "cache_creation_input_token_cost": 3.75e-6, "cache_creation_input_token_cost_above_1hr": 6e-6,
    "input_cost_per_token_above_200k_tokens": 6e-6, "output_cost_per_token_above_200k_tokens": 2.25e-5, "cache_read_input_token_cost_above_200k_tokens": 6e-7, "cache_creation_input_token_cost_above_200k_tokens": 7.5e-6},
  "claude-sonnet-4": {"input_cost_per_token": 3e-6, "output_cost_per_token": 1.5e-5, "cache_read_input_token_cost": 3e-7, "cache_creation_input_token_cost": 3.75e-6, "cache_creation_input_token_cost_above_1hr": 6e-6},
  "claude-haiku-4-5": {"input_cost_per_token": 1e-6, "output_cost_per_token": 5e-6, "cache_read_input_token_cost": 1e-7, "cache_creation_input_token_cost": 1.25e-6, "cache_creation_input_token_cost_above_1hr": 2e-6},
  "claude-3-5-haiku": {"input_cost_per_token": 8e-7, "output_cost_per_token": 4e-6, "cache_read_input_token_cost": 8e-8, "cache_creation_input_token_cost": 1e-6},
  "gpt-5": {"input_cost_per_token": 1.25e-6, "output_cost_per_token": 1e-5, "cache_read_input_token_cost": 1.25e-7},
  "gpt-5-codex": {"input_cost_per_token": 1.25e-6, "output_cost_per_token": 1e-5, "cache_read_input_token_cost": 1.25e-7},
  "gpt-5.1": {"input_cost_per_token": 1.25e-6, "output_cost_per_token": 1e-5, "cache_read_input_token_cost": 1.25e-7},
  "gpt-5.1-codex": {"input_cost_per_token": 1.25e-6, "output_cost_per_token": 1e-5, "cache_read_input_token_cost": 1.25e-7},
  "gpt-5-mini": {"input_cost_per_token": 2.5e-7, "output_cost_per_token": 2e-6, "cache_read_input_token_cost": 2.5e-8},
  "gpt-5.2": {"input_cost_per_token": 1.75e-6, "output_cost_per_token": 1.4e-5, "cache_read_input_token_cost": 1.75e-7}
}"#;
