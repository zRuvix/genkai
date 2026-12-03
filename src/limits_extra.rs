//! Limits for Cursor, Antigravity and OpenCode Go.
//! Each returns None when the provider is not set up here, so it is simply not shown.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use chrono::{DateTime, TimeZone, Utc};
use serde_json::{json, Value};

use crate::limits::{clamp, LimitWindow, ProviderLimits};
use crate::model::Provider;

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .redirects(0)
        .build()
}

fn http_error(err: ureq::Error, who: &str) -> String {
    match err {
        ureq::Error::Status(401 | 403, _) => {
            format!("{who} rejected the stored sign-in. Sign in again.")
        }
        ureq::Error::Status(429, _) => {
            format!("{who} is rate-limiting usage checks; try again soon.")
        }
        ureq::Error::Status(code, _) => format!("{who} usage endpoint returned HTTP {code}."),
        other => format!("Could not reach {who}: {other}"),
    }
}

fn window(
    id: &str,
    label: &str,
    used: f64,
    resets_at: Option<DateTime<Utc>>,
    mins: Option<u64>,
) -> LimitWindow {
    LimitWindow {
        id: id.into(),
        label: label.into(),
        used_percent: clamp(used),
        resets_at,
        window_minutes: mins,
        reset_since_snapshot: false,
    }
}

fn parse_time(v: Option<&Value>) -> Option<DateTime<Utc>> {
    match v? {
        Value::String(s) => DateTime::parse_from_rfc3339(s)
            .ok()
            .map(|d| d.with_timezone(&Utc))
            .or_else(|| {
                s.parse::<i64>()
                    .ok()
                    .and_then(|ms| Utc.timestamp_millis_opt(ms).single())
            }),
        Value::Number(n) => n
            .as_i64()
            .and_then(|ms| Utc.timestamp_millis_opt(ms).single()),
        _ => None,
    }
    .filter(|t| t.timestamp() > 0)
}

// ---------------------------------------------------------------- Cursor

const CURSOR_API: &str = "https://api2.cursor.sh";

/// Cursor sign-in from the environment: an access token, or a user API key
/// (created in the Cursor dashboard) that is exchanged for one. The Cursor app's own
/// session is stored encrypted by the OS, so it is deliberately not read.
fn cursor_token() -> Option<Result<String, String>> {
    if let Ok(t) = std::env::var("CURSOR_AUTH_TOKEN") {
        if !t.trim().is_empty() {
            return Some(Ok(t.trim().to_string()));
        }
    }
    let key = std::env::var("CURSOR_API_KEY")
        .ok()
        .filter(|k| !k.trim().is_empty())?;
    let exchanged = agent()
        .post(&format!("{CURSOR_API}/auth/exchange_user_api_key"))
        .set("Authorization", &format!("Bearer {}", key.trim()))
        .send_json(json!({}))
        .map_err(|e| http_error(e, "Cursor"))
        .and_then(|r| r.into_json::<Value>().map_err(|e| e.to_string()))
        .and_then(|v| {
            v.get("accessToken")
                .and_then(Value::as_str)
                .map(str::to_string)
                .ok_or_else(|| "Cursor did not return a token.".into())
        });
    Some(exchanged)
}

pub fn cursor(offline: bool) -> Option<ProviderLimits> {
    let token = cursor_token()?;
    let mut out = ProviderLimits::empty(Provider::Cursor, "Cursor dashboard API");
    if offline {
        out.error = Some("Skipped (--offline).".into());
        return Some(out);
    }
    let token = match token {
        Ok(t) => t,
        Err(e) => {
            out.error = Some(e);
            return Some(out);
        }
    };
    let body: Value = match agent()
        .post(&format!(
            "{CURSOR_API}/aiserver.v1.DashboardService/GetCurrentPeriodUsage"
        ))
        .set("Authorization", &format!("Bearer {token}"))
        .set("connect-protocol-version", "1")
        .set("x-cursor-client-type", "cli")
        .send_json(json!({}))
    {
        Ok(r) => match r.into_json() {
            Ok(v) => v,
            Err(e) => {
                out.error = Some(format!("Unexpected Cursor response: {e}"));
                return Some(out);
            }
        },
        Err(e) => {
            out.error = Some(http_error(e, "Cursor"));
            return Some(out);
        }
    };
    out.checked_at = Some(Utc::now());
    let resets_at = parse_time(body.get("billingCycleEnd"));
    let start = parse_time(body.get("billingCycleStart"));
    let mins = match (start, resets_at) {
        (Some(s), Some(e)) if e > s => Some(((e - s).num_minutes()) as u64),
        _ => None,
    };
    for (key, label) in [
        ("totalPercentUsed", "Monthly · Total"),
        ("autoPercentUsed", "Monthly · Auto"),
        ("apiPercentUsed", "Monthly · API"),
    ] {
        if let Some(p) = body
            .pointer(&format!("/planUsage/{key}"))
            .and_then(Value::as_f64)
        {
            out.windows.push(window(key, label, p, resets_at, mins));
        }
    }
    if out.windows.is_empty() {
        out.notes
            .push("This Cursor account reports no plan usage.".into());
    }
    Some(out)
}

// ---------------------------------------------------------------- Antigravity

fn agy_path() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "agy.exe" } else { "agy" };
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            for name in [exe, "agy.cmd", "agy.bat"] {
                let p = dir.join(name);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    let home = dirs::home_dir()?;
    [
        home.join(".gemini")
            .join("antigravity-cli")
            .join("bin")
            .join(exe),
        home.join(".antigravity").join("bin").join(exe),
    ]
    .into_iter()
    .find(|p| p.is_file())
}

pub fn antigravity(offline: bool) -> Option<ProviderLimits> {
    let installed = dirs::home_dir().is_some_and(|h| {
        h.join(".gemini").join("antigravity-cli").is_dir()
            || h.join(".gemini").join("antigravity").is_dir()
    });
    let agy = agy_path();
    if !installed && agy.is_none() {
        return None;
    }
    let mut out = ProviderLimits::empty(Provider::Antigravity, "agy usage");
    if offline {
        out.error = Some("Skipped (--offline).".into());
        return Some(out);
    }
    let Some(agy) = agy else {
        out.error = Some(
            "The `agy` CLI was not found on PATH. Install Antigravity 1.5.22+ to see its limits."
                .into(),
        );
        return Some(out);
    };
    let child = Command::new(&agy)
        .args(["usage", "--json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let output = match child.and_then(|c| wait_with_timeout(c, Duration::from_secs(20))) {
        Ok(Some(o)) => o,
        Ok(None) => {
            out.error = Some("`agy usage` did not answer in time.".into());
            return Some(out);
        }
        Err(e) => {
            out.error = Some(format!("Could not run `agy usage`: {e}"));
            return Some(out);
        }
    };
    let parsed: Option<Value> = serde_json::from_slice(&output).ok();
    let Some(body) = parsed.filter(|v| v.get("status").and_then(Value::as_str) == Some("SUCCESS"))
    else {
        out.error = Some(
            "Could not read Antigravity limits. Sign in with Google in Antigravity, then retry."
                .into(),
        );
        return Some(out);
    };
    out.checked_at = Some(Utc::now());
    for group in body
        .pointer("/command/data/groups")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let group_name = group
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Antigravity");
        for bucket in group
            .get("buckets")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(remaining) = bucket.get("remaining_fraction").and_then(Value::as_f64) else {
                continue;
            };
            let (label, mins) = match bucket.get("window").and_then(Value::as_str) {
                Some("5h") => ("5-hour".to_string(), Some(300)),
                Some("weekly") => ("Weekly".to_string(), Some(7 * 24 * 60)),
                _ => (
                    bucket
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("Quota")
                        .to_string(),
                    None,
                ),
            };
            let id = bucket.get("id").and_then(Value::as_str).unwrap_or("bucket");
            // An untouched bucket reports the Unix epoch: its window has not started.
            let resets = parse_time(bucket.get("reset_time"));
            out.windows.push(window(
                id,
                &format!("{group_name} · {label}"),
                (1.0 - remaining) * 100.0,
                resets,
                mins,
            ));
        }
    }
    if out.windows.is_empty() {
        out.notes
            .push("Antigravity returned no quota buckets (API-key sign-ins have none).".into());
    }
    Some(out)
}

fn wait_with_timeout(
    mut child: std::process::Child,
    timeout: Duration,
) -> std::io::Result<Option<Vec<u8>>> {
    use std::io::Read;
    let mut stdout = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(s) = stdout.as_mut() {
            let _ = s.read_to_end(&mut buf);
        }
        buf
    });
    let start = std::time::Instant::now();
    loop {
        if child.try_wait()?.is_some() {
            return Ok(reader.join().ok());
        }
        if start.elapsed() > timeout {
            let _ = child.kill();
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

// ---------------------------------------------------------------- OpenCode Go

fn opencode_go_key() -> Option<String> {
    let data = match std::env::var("XDG_DATA_HOME") {
        Ok(d) if !d.trim().is_empty() => PathBuf::from(d),
        _ => dirs::home_dir()?.join(".local").join("share"),
    };
    let stored = std::fs::read_to_string(data.join("opencode").join("auth.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| {
            v.pointer("/opencode-go/key")
                .and_then(Value::as_str)
                .map(str::to_string)
        });
    stored
        .or_else(|| std::env::var("OPENCODE_API_KEY").ok())
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty())
}

pub fn opencode_go(offline: bool) -> Option<ProviderLimits> {
    let key = opencode_go_key()?;
    let mut out = ProviderLimits::empty(Provider::OpenCode, "OpenCode Go usage API");
    out.plan = Some("go".into());
    if offline {
        out.error = Some("Skipped (--offline).".into());
        return Some(out);
    }
    let body: Value = match agent()
        .get("https://opencode.ai/zen/go/v1/usage")
        .set("Authorization", &format!("Bearer {key}"))
        .call()
    {
        Ok(r) => match r.into_json() {
            Ok(v) => v,
            Err(e) => {
                out.error = Some(format!("Unexpected OpenCode response: {e}"));
                return Some(out);
            }
        },
        Err(e) => {
            out.error = Some(http_error(e, "OpenCode"));
            return Some(out);
        }
    };
    out.checked_at = Some(Utc::now());
    for (key, label, mins) in [
        ("rolling", "Session (5h)", Some(300)),
        ("weekly", "Weekly", Some(7 * 24 * 60)),
        ("monthly", "Monthly", None),
    ] {
        let Some(w) = body.pointer(&format!("/usage/{key}")) else {
            continue;
        };
        if let Some(p) = w.get("percent").and_then(Value::as_f64) {
            out.windows
                .push(window(key, label, p, parse_time(w.get("resetsAt")), mins));
        }
    }
    Some(out)
}
