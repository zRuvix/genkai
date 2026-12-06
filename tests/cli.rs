use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use chrono::Utc;
use serde_json::{json, Value};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let stamp = Utc::now().timestamp_micros();
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("genkai-test-{}-{stamp}-{id}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn config(&self, value: Value) {
        fs::write(self.0.join("config.json"), value.to_string()).unwrap();
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_genkai"))
            .args(["--offline", "--no-color"])
            .args(args)
            .env("GENKAI_CONFIG", self.0.join("config.json"))
            .env("PI_CODING_AGENT_SESSION_DIR", self.0.join("pi"))
            .env("PI_CODING_AGENT_DIR", self.0.join("pi"))
            .output()
            .unwrap()
    }

    fn json(&self, args: &[&str]) -> Value {
        let output = self.run(args);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn exports_selected_sections_and_keeps_session_ids_case_sensitive() {
    let fixture = Fixture::new();
    let pi = fixture.0.join("pi");
    fs::create_dir(&pi).unwrap();
    fixture.config(json!({
        "prices": { "fixture/custom": { "input": 1_000_000, "output": 0 } },
    }));
    for (index, session) in ["Case", "case"].into_iter().enumerate() {
        let meta = json!({ "type": "session", "id": session });
        let usage = json!({
            "type": "usage", "id": format!("message-{index}"),
            "timestamp": Utc::now() - chrono::Duration::minutes(1 + index as i64),
            "provider": "fixture", "model": "custom", "usage": { "input": 2, "output": 1 },
        });
        fs::write(
            pi.join(format!("{index}.jsonl")),
            format!("{meta}\n{usage}\n"),
        )
        .unwrap();
    }

    let selected = fixture.json(&["-p", "pi", "export", "--include", "cost,tokens"]);
    assert_eq!(selected["providers"], json!(["pi"]));
    assert_eq!(selected["cost"]["total"]["costUsd"], json!(4.0));
    assert_eq!(selected["tokens"]["total"]["totalTokens"], 6);
    assert!(selected.get("limits").is_none());

    let limits = fixture.json(&["-p", "pi", "export", "limit"]);
    assert_eq!(limits["limits"], json!([]));
    assert!(limits.get("cost").is_none());

    let prices = fixture.json(&["prices", "fixture/custom", "--json"]);
    assert_eq!(
        prices["models"]["fixture/custom"]["input"],
        json!(1_000_000.0)
    );

    let sessions = fixture.json(&["-p", "pi", "sessions", "-n", "2", "--json"]);
    assert_eq!(sessions["sessions"][0]["key"], "pi:Case");
    assert_eq!(sessions["sessions"][1]["key"], "pi:case");
    let latest = fixture.json(&["-p", "pi", "sessions", "-n", "1", "--json"]);
    assert_eq!(latest["sessions"].as_array().unwrap().len(), 1);
    assert_eq!(latest["sessions"][0]["requests"], 1);

    let long_range = fixture.json(&["-p", "pi", "export", "tokens", "--range", "50000000d"]);
    assert_eq!(long_range["tokens"]["total"]["totalTokens"], 6);
}

#[test]
fn uses_the_latest_recorded_codex_limits() {
    let fixture = Fixture::new();
    let sessions = fixture.0.join("sessions");
    fs::create_dir(&sessions).unwrap();
    fixture.config(json!({ "codexDirs": [fixture.0] }));
    for (used, minutes_ago) in [(12, 60), (87, 5)] {
        let log = sessions.join(format!("{used}.jsonl"));
        let item = json!({
            "timestamp": Utc::now() - chrono::Duration::minutes(minutes_ago),
            "payload": { "rate_limits": { "primary": { "used_percent": used } } },
        });
        fs::write(&log, item.to_string()).unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(log)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(used))
            .unwrap();
    }
    let result = fixture.json(&["-p", "codex", "export", "limits"]);
    assert_eq!(
        result["limits"][0]["windows"][0]["usedPercent"],
        json!(87.0)
    );
}

#[test]
fn rejects_oversized_dates_without_panicking() {
    let fixture = Fixture::new();
    for args in [
        ["export", "--range", "999999999999999d"],
        ["app", "--days", "999999999999999"],
    ] {
        let result = fixture.run(&args);
        assert_eq!(result.status.code(), Some(1));
        assert!(
            String::from_utf8_lossy(&result.stderr).contains("outside the supported date range")
        );
    }
}
