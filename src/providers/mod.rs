pub mod antigravity;
pub mod claude;
pub mod codex;
pub mod grok;
pub mod muse;
pub mod opencode;
pub mod pi;

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use chrono::{DateTime, TimeDelta, Utc};

/// Files under `dir` with one of `exts`, skipping any last written before `since`
/// (such a file cannot hold records inside the window).
pub fn walk_files(dir: &Path, since: Option<DateTime<Utc>>, exts: &[&str]) -> Vec<PathBuf> {
    walkdir::WalkDir::new(dir)
        .follow_links(true)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .filter(|e| {
            e.path()
                .extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| exts.contains(&x))
        })
        .filter(|e| match since {
            Some(since) => e
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .is_some_and(|m| modified_since(m, since)),
            None => true,
        })
        .map(|e| e.into_path())
        .collect()
}

fn modified_since(modified: SystemTime, since: DateTime<Utc>) -> bool {
    // A valid Chrono date can predate the platform's earliest SystemTime.
    let cutoff = since - DateTime::UNIX_EPOCH;
    match modified.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(age) => TimeDelta::from_std(age).map_or(true, |delta| delta >= cutoff),
        Err(err) => TimeDelta::from_std(err.duration()).is_ok_and(|delta| -delta >= cutoff),
    }
}

/// Calls `f` for each line of a JSONL file that contains one of `markers`.
/// Raw byte matching skips most lines without a JSON parse.
pub fn for_each_marked_line(path: &Path, markers: &[&[u8]], mut f: impl FnMut(&[u8])) {
    let Ok(file) = File::open(path) else { return };
    let mut reader = BufReader::with_capacity(256 * 1024, file);
    let mut line = Vec::with_capacity(16 * 1024);
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        if markers.iter().any(|m| contains(&line, m)) {
            f(&line);
        }
    }
}

pub fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || haystack.len() < needle.len() {
        return needle.is_empty();
    }
    let first = needle[0];
    let last_start = haystack.len() - needle.len();
    let mut i = 0;
    while i <= last_start {
        match haystack[i..=last_start].iter().position(|&b| b == first) {
            None => return false,
            Some(offset) => {
                i += offset;
                if &haystack[i..i + needle.len()] == needle {
                    return true;
                }
                i += 1;
            }
        }
    }
    false
}
