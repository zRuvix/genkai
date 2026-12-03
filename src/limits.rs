//! Subscription limits (5-hour session, weekly, monthly windows).
//! - Claude: Claude Code's OAuth usage endpoint, using the sign-in Claude Code already stored.
//! - Codex: the latest `rate_limits` snapshot Codex wrote into its rollout logs (offline).

use std::path::PathBuf;
use std::time::Duration;

use chrono::{DateTime, TimeZone, Utc};
use serde::Serialize;
use serde_json::Value;

use crate::config::{expand_home, Config};
use crate::model::Provider;
use crate::providers::codex;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LimitWindow {
    pub id: String,
    pub label: String,
    pub used_percent: f64,
    pub resets_at: Option<DateTime<Utc>>,
    pub window_minutes: Option<u64>,
    /// The window reset after the snapshot was taken, so `used_percent` is stale.
    pub reset_since_snapshot: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderLimits {
    pub provider: Provider,
    pub plan: Option<String>,
    pub source: String,
    pub checked_at: Option<DateTime<Utc>>,
    pub windows: Vec<LimitWindow>,
    pub notes: Vec<String>,
    pub error: Option<String>,
}

impl ProviderLimits {
    pub fn empty(provider: Provider, source: &str) -> Self {
        ProviderLimits {
            provider,
            plan: None,
            source: source.into(),
            checked_at: None,
            windows: vec![],
            notes: vec![],
            error: None,
        }
    }
}

/// Limits for each provider that is set up on this machine. Providers with nothing to read
/// (not installed, not signed in, or no limits API) are left out rather than shown as errors.
pub fn read_all(cfg: &Config, providers: &[Provider], offline: bool) -> Vec<ProviderLimits> {
    std::thread::scope(|scope| {
        let handles: Vec<_> = providers
            .iter()
            .map(|&p| {
                scope.spawn(move || match p {
                    Provider::Claude => Some(claude_limits(cfg, offline)),
                    Provider::Codex => codex_configured(cfg).then(|| codex_limits(cfg)),
                    Provider::Cursor => crate::limits_extra::cursor(offline),
                    Provider::Antigravity => crate::limits_extra::antigravity(offline),
                    Provider::OpenCode => crate::limits_extra::opencode_go(offline),
                    Provider::Grok | Provider::Pi | Provider::Muse => None,
                })
            })
            .collect();
        handles
            .into_iter()
            .filter_map(|h| h.join().ok().flatten())
            .collect()
    })
}

fn codex_configured(cfg: &Config) -> bool {
    codex::homes(cfg)
        .iter()
        .any(|h| h.join("sessions").is_dir())
}

pub fn clamp(p: f64) -> f64 {
    if p.is_finite() {
        p.clamp(0.0, 100.0)
    } else {
        0.0
    }
}

// ---------------------------------------------------------------- Codex

fn codex_window(
    id: &str,
    w: &Value,
    fallback_mins: u64,
    taken_at: DateTime<Utc>,
) -> Option<LimitWindow> {
    let used = w.get("used_percent").and_then(Value::as_f64)?;
    let mins = w
        .get("window_minutes")
        .and_then(Value::as_u64)
        .unwrap_or(fallback_mins);
    let resets_at = w
        .get("resets_at")
        .and_then(Value::as_i64)
        .filter(|s| *s > 0)
        .and_then(|s| Utc.timestamp_opt(s, 0).single());
    let now = Utc::now();
    let reset_since = resets_at.is_some_and(|r| r <= now && r > taken_at);
    Some(LimitWindow {
        id: id.into(),
        label: window_label(mins),
        used_percent: if reset_since { 0.0 } else { clamp(used) },
        resets_at,
        window_minutes: Some(mins),
        reset_since_snapshot: reset_since,
    })
}

fn window_label(mins: u64) -> String {
    if mins >= 30 * 24 * 60 {
        "Monthly".into()
    } else if mins >= 7 * 24 * 60 {
        "Weekly".into()
    } else if mins.is_multiple_of(60) {
        format!("Session ({}h)", mins / 60)
    } else {
        format!("Session ({mins}m)")
    }
}

fn codex_limits(cfg: &Config) -> ProviderLimits {
    let mut out = ProviderLimits::empty(Provider::Codex, "latest snapshot in Codex session logs");
    let Some((taken_at, limits)) = codex::latest_rate_limits(cfg) else {
        out.error = Some(
            "No rate-limit snapshot found. Run a Codex turn while signed in with ChatGPT.".into(),
        );
        return out;
    };
    out.checked_at = Some(taken_at);
    let plan = limits
        .get("plan_type")
        .and_then(Value::as_str)
        .map(str::to_string);
    let monthly_plan = matches!(plan.as_deref(), Some("free") | Some("go"));
    out.plan = plan;
    let primary_fallback = if monthly_plan { 30 * 24 * 60 } else { 300 };
    if let Some(w) = limits.get("primary").filter(|v| v.is_object()) {
        out.windows
            .extend(codex_window("primary", w, primary_fallback, taken_at));
    }
    if let Some(w) = limits.get("secondary").filter(|v| v.is_object()) {
        out.windows
            .extend(codex_window("secondary", w, 7 * 24 * 60, taken_at));
    }
    if let Some(ind) = limits.get("individual_limit").filter(|v| v.is_object()) {
        if let Some(remaining) = ind.get("remaining_percent").and_then(Value::as_f64) {
            out.windows.push(LimitWindow {
                id: "individual".into(),
                label: "Monthly credit limit".into(),
                used_percent: clamp(100.0 - remaining),
                resets_at: ind
                    .get("resets_at")
                    .and_then(Value::as_i64)
                    .and_then(|s| Utc.timestamp_opt(s, 0).single()),
                window_minutes: None,
                reset_since_snapshot: false,
            });
        }
    }
    if let Some(credits) = limits.get("credits").filter(|v| v.is_object()) {
        if credits.get("unlimited").and_then(Value::as_bool) == Some(true) {
            out.notes.push("Credits: unlimited".into());
        } else if credits.get("has_credits").and_then(Value::as_bool) == Some(true) {
            let balance = credits
                .get("balance")
                .map(|b| b.to_string())
                .unwrap_or_default();
            out.notes
                .push(format!("Credits balance: {}", balance.trim_matches('"')));
        }
    }
    if let Some(reached) = limits
        .get("rate_limit_reached_type")
        .and_then(Value::as_str)
    {
        out.notes.push(format!("Limit reached: {reached}"));
    }
    out
}

// ---------------------------------------------------------------- Claude

const CLAUDE_USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";

struct ClaudeCredentials {
    access_token: String,
    subscription: Option<String>,
    expires_at: Option<DateTime<Utc>>,
}

fn claude_credential_files(cfg: &Config) -> Vec<PathBuf> {
    let mut homes: Vec<PathBuf> = cfg.claude_dirs.iter().map(|d| expand_home(d)).collect();
    if let Ok(env) = std::env::var("CLAUDE_CONFIG_DIR") {
        homes.extend(
            env.split(',')
                .filter(|s| !s.trim().is_empty())
                .map(expand_home),
        );
    }
    if let Some(home) = dirs::home_dir() {
        homes.push(home.join(".claude"));
    }
    homes
        .into_iter()
        .map(|h| h.join(".credentials.json"))
        .collect()
}

fn parse_credentials(text: &str) -> Option<ClaudeCredentials> {
    let v: Value = serde_json::from_str(text).ok()?;
    let oauth = v.get("claudeAiOauth")?;
    Some(ClaudeCredentials {
        access_token: oauth.get("accessToken")?.as_str()?.to_string(),
        subscription: oauth
            .get("subscriptionType")
            .and_then(Value::as_str)
            .map(str::to_string),
        expires_at: oauth
            .get("expiresAt")
            .and_then(Value::as_i64)
            .and_then(|ms| Utc.timestamp_millis_opt(ms).single()),
    })
}

fn read_claude_credentials(cfg: &Config) -> Option<ClaudeCredentials> {
    for file in claude_credential_files(cfg) {
        if let Ok(text) = std::fs::read_to_string(&file) {
            if let Some(c) = parse_credentials(&text) {
                return Some(c);
            }
        }
    }
    // macOS keeps Claude Code's sign-in in the login Keychain.
    if cfg!(target_os = "macos") {
        let output = std::process::Command::new("security")
            .args([
                "find-generic-password",
                "-s",
                "Claude Code-credentials",
                "-w",
            ])
            .output()
            .ok()?;
        if output.status.success() {
            return parse_credentials(&String::from_utf8_lossy(&output.stdout));
        }
    }
    None
}

fn claude_window_label(id: &str) -> String {
    match id {
        "five_hour" => "Session (5h)".into(),
        "seven_day" => "Weekly".into(),
        other => {
            let rest = other.strip_prefix("seven_day_").unwrap_or(other);
            let pretty: Vec<String> = rest
                .split('_')
                .filter(|s| !s.is_empty())
                .map(|s| {
                    let mut c = s.chars();
                    c.next()
                        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                        .unwrap_or_default()
                })
                .collect();
            if other.starts_with("seven_day_") {
                format!("Weekly · {}", pretty.join(" "))
            } else {
                pretty.join(" ")
            }
        }
    }
}

fn claude_limits(cfg: &Config, offline: bool) -> ProviderLimits {
    let mut out = ProviderLimits::empty(Provider::Claude, "Claude OAuth usage endpoint");
    if offline {
        out.error = Some("Skipped (--offline): Claude limits are only available online.".into());
        return out;
    }
    let Some(creds) = read_claude_credentials(cfg) else {
        out.error = Some("No Claude Code sign-in found. Run `claude` and log in with a Claude subscription (API-key accounts have no subscription limits).".into());
        return out;
    };
    out.plan = creds.subscription.clone();
    if creds.expires_at.is_some_and(|e| e <= Utc::now()) {
        out.error = Some(
            "Claude Code's sign-in token has expired. Run `claude` once to refresh it.".into(),
        );
        return out;
    }

    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .build();
    let response = agent
        .get(CLAUDE_USAGE_URL)
        .set("Authorization", &format!("Bearer {}", creds.access_token))
        .set("anthropic-beta", "oauth-2025-04-20")
        .set("Accept", "application/json")
        .set("User-Agent", concat!("genkai/", env!("CARGO_PKG_VERSION")))
        .call();
    let body: Value = match response {
        Ok(r) => match r.into_json() {
            Ok(v) => v,
            Err(e) => {
                out.error = Some(format!("Could not parse the usage response: {e}"));
                return out;
            }
        },
        Err(ureq::Error::Status(code, _)) => {
            out.error = Some(match code {
                401 | 403 => {
                    "Claude rejected the stored sign-in. Run `claude` to log in again.".into()
                }
                429 => "Claude is rate-limiting usage checks; try again in a minute.".into(),
                _ => format!("Claude usage endpoint returned HTTP {code}."),
            });
            return out;
        }
        Err(e) => {
            out.error = Some(format!("Could not reach Claude: {e}"));
            return out;
        }
    };
    out.checked_at = Some(Utc::now());

    let Some(obj) = body.as_object() else {
        out.error = Some("Unexpected usage response.".into());
        return out;
    };
    let mut keys: Vec<&String> = obj.keys().collect();
    let rank = |k: &str| match k {
        "five_hour" => 0,
        "seven_day" => 1,
        _ => 2,
    };
    keys.sort_by(|a, b| rank(a).cmp(&rank(b)).then(a.cmp(b)));
    for key in keys {
        let w = &obj[key];
        let Some(used) = w.get("utilization").and_then(Value::as_f64) else {
            continue;
        };
        if key == "extra_usage" {
            continue;
        }
        let resets_at = w
            .get("resets_at")
            .and_then(Value::as_str)
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|d| d.with_timezone(&Utc));
        out.windows.push(LimitWindow {
            id: key.clone(),
            label: claude_window_label(key),
            used_percent: clamp(used),
            resets_at,
            window_minutes: match key.as_str() {
                "five_hour" => Some(300),
                k if k.starts_with("seven_day") => Some(7 * 24 * 60),
                _ => None,
            },
            reset_since_snapshot: false,
        });
    }
    if let Some(extra) = obj
        .get("extra_usage")
        .filter(|e| e.get("is_enabled").and_then(Value::as_bool) == Some(true))
    {
        let used = extra.get("used_credits").and_then(Value::as_f64);
        let limit = extra.get("monthly_limit").and_then(Value::as_f64);
        let pct = match (used, limit) {
            (Some(u), Some(l)) if l > 0.0 => Some(u / l * 100.0),
            _ => extra.get("utilization").and_then(Value::as_f64),
        };
        if let Some(pct) = pct {
            out.windows.push(LimitWindow {
                id: "extra_usage".into(),
                label: "Extra usage (monthly)".into(),
                used_percent: clamp(pct),
                resets_at: None,
                window_minutes: None,
                reset_since_snapshot: false,
            });
        }
        if limit == Some(0.0) {
            out.notes
                .push("Extra usage is enabled with a $0 cap.".into());
        }
    }
    if out.windows.is_empty() {
        out.notes
            .push("No subscription windows reported for this account.".into());
    }
    out
}
