//! Terminal output primitives: colors, tables, bars and number formatting.

use std::sync::atomic::{AtomicBool, Ordering};

use chrono::{DateTime, Utc};

static COLOR: AtomicBool = AtomicBool::new(true);

pub fn set_color(enabled: bool) {
    COLOR.store(enabled, Ordering::Relaxed);
}

fn paint(code: &str, s: impl std::fmt::Display) -> String {
    if COLOR.load(Ordering::Relaxed) {
        format!("\x1b[{code}m{s}\x1b[0m")
    } else {
        s.to_string()
    }
}

pub fn bold(s: impl std::fmt::Display) -> String {
    paint("1", s)
}
pub fn dim(s: impl std::fmt::Display) -> String {
    paint("2", s)
}
pub fn red(s: impl std::fmt::Display) -> String {
    paint("31", s)
}
pub fn green(s: impl std::fmt::Display) -> String {
    paint("32", s)
}
pub fn yellow(s: impl std::fmt::Display) -> String {
    paint("33", s)
}
pub fn blue(s: impl std::fmt::Display) -> String {
    paint("34", s)
}
pub fn magenta(s: impl std::fmt::Display) -> String {
    paint("35", s)
}
pub fn cyan(s: impl std::fmt::Display) -> String {
    paint("36", s)
}

/// Display width, ignoring ANSI escapes.
pub fn width(s: &str) -> usize {
    let mut n = 0;
    let mut in_escape = false;
    for c in s.chars() {
        if in_escape {
            if c == 'm' {
                in_escape = false;
            }
        } else if c == '\x1b' {
            in_escape = true;
        } else {
            n += 1;
        }
    }
    n
}

pub fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(max.saturating_sub(1)).collect();
        t.push('…');
        t
    }
}

#[derive(Clone, Copy)]
pub enum Align {
    Left,
    Right,
}

pub struct Table {
    headers: Vec<String>,
    align: Vec<Align>,
    rows: Vec<Vec<String>>,
    footer: Option<Vec<String>>,
}

impl Table {
    pub fn new(headers: &[(&str, Align)]) -> Table {
        Table {
            headers: headers.iter().map(|(h, _)| h.to_string()).collect(),
            align: headers.iter().map(|(_, a)| *a).collect(),
            rows: vec![],
            footer: None,
        }
    }

    pub fn row(&mut self, cells: Vec<String>) {
        self.rows.push(cells);
    }

    pub fn footer(&mut self, cells: Vec<String>) {
        self.footer = Some(cells);
    }

    pub fn print(&self) {
        let cols = self.headers.len();
        let mut widths: Vec<usize> = self.headers.iter().map(|h| width(h)).collect();
        for row in self.rows.iter().chain(self.footer.iter()) {
            for (i, cell) in row.iter().enumerate().take(cols) {
                widths[i] = widths[i].max(width(cell));
            }
        }
        let line = |cells: &[String]| -> String {
            let mut out = String::from("  ");
            for (i, cell) in cells.iter().enumerate().take(cols) {
                let pad = widths[i].saturating_sub(width(cell));
                match self.align[i] {
                    Align::Left => {
                        out.push_str(cell);
                        if i + 1 < cols {
                            out.push_str(&" ".repeat(pad));
                        }
                    }
                    Align::Right => {
                        out.push_str(&" ".repeat(pad));
                        out.push_str(cell);
                    }
                }
                if i + 1 < cols {
                    out.push_str("   ");
                }
            }
            out.trim_end().to_string()
        };
        let headers: Vec<String> = self.headers.iter().map(dim).collect();
        println!("{}", line(&headers));
        let total: usize = widths.iter().sum::<usize>() + 3 * cols.saturating_sub(1);
        println!("  {}", dim("─".repeat(total)));
        for row in &self.rows {
            println!("{}", line(row));
        }
        if let Some(footer) = &self.footer {
            println!("  {}", dim("─".repeat(total)));
            let bolded: Vec<String> = footer.iter().map(bold).collect();
            println!("{}", line(&bolded));
        }
    }
}

pub fn section(title: &str) {
    println!();
    println!("  {}", bold(cyan(title.to_uppercase())));
}

pub fn tokens(n: u64) -> String {
    let n = n as f64;
    if n >= 1e9 {
        format!("{:.2}B", n / 1e9)
    } else if n >= 1e6 {
        format!("{:.1}M", n / 1e6)
    } else if n >= 1e3 {
        format!("{:.1}K", n / 1e3)
    } else {
        format!("{}", n as u64)
    }
}

pub fn int(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn usd(v: f64) -> String {
    if v == 0.0 {
        return "$0.00".into();
    }
    if v.abs() < 0.01 {
        return "<$0.01".into();
    }
    let cents = (v * 100.0).round() as u64;
    format!("${}.{:02}", int(cents / 100), cents % 100)
}

pub fn pct(v: f64) -> String {
    if v >= 10.0 || v == 0.0 {
        format!("{v:.0}%")
    } else {
        format!("{v:.1}%")
    }
}

/// Colored usage bar: green < 50%, yellow < 80%, red above.
pub fn bar(percent: f64, cells: usize) -> String {
    let p = percent.clamp(0.0, 100.0) / 100.0;
    let filled = ((p * cells as f64).round() as usize).min(cells);
    let fill = "█".repeat(filled);
    let rest = "░".repeat(cells - filled);
    let fill = if percent >= 80.0 {
        red(fill)
    } else if percent >= 50.0 {
        yellow(fill)
    } else {
        green(fill)
    };
    format!("{fill}{}", dim(rest))
}

/// Proportional bar for relative values (e.g. cost per day).
pub fn share_bar(value: f64, max: f64, cells: usize) -> String {
    if max <= 0.0 || value <= 0.0 {
        return String::new();
    }
    let eighths = ((value / max) * (cells * 8) as f64).round() as usize;
    let full = eighths / 8;
    let part = eighths % 8;
    let partials = ["", "▏", "▎", "▍", "▌", "▋", "▊", "▉"];
    blue(format!("{}{}", "█".repeat(full), partials[part]))
}

pub fn sparkline(values: &[f64]) -> String {
    let max = values.iter().cloned().fold(0.0_f64, f64::max);
    let ticks = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    values
        .iter()
        .map(|v| {
            if max <= 0.0 || *v <= 0.0 {
                ' '
            } else {
                ticks[(((v / max) * 7.0).round() as usize).min(7)]
            }
        })
        .collect()
}

pub fn duration_words(secs: i64) -> String {
    let secs = secs.max(0);
    let (d, h, m) = (secs / 86_400, (secs % 86_400) / 3600, (secs % 3600) / 60);
    if d > 0 {
        format!("{d}d {h}h")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else {
        format!("{}m", m.max(1))
    }
}

pub fn ago(t: DateTime<Utc>) -> String {
    let secs = (Utc::now() - t).num_seconds();
    if secs < 60 {
        "just now".into()
    } else {
        format!("{} ago", duration_words(secs))
    }
}

pub fn until(t: DateTime<Utc>) -> String {
    let secs = (t - Utc::now()).num_seconds();
    if secs <= 0 {
        "now".into()
    } else {
        format!("in {}", duration_words(secs))
    }
}

/// Last path component of a working directory, for compact project names.
pub fn project_name(cwd: &str) -> String {
    let trimmed = cwd.trim_end_matches(['/', '\\']);
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(trimmed)
        .to_string()
}
