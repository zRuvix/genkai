<p align="center">
  <img src="assets/logo.png" width="104" alt="genkai logo">
</p>

<h1 align="center">genkai <sub><sup>限界</sup></sub></h1>

<p align="center">
  Token usage, API-equivalent costs and subscription limits for your AI coding agents.<br>
  In your terminal, or in a frosted desktop panel.
</p>

<p align="center">
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-f2c14e"></a>
  <img alt="Rust" src="https://img.shields.io/badge/rust-stable-e8774f">
  <img alt="Platforms" src="https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux-6ea8fe">
</p>

<p align="center">
  <img src="docs/screenshots/cost.png" alt="genkai desktop panel, Cost view" width="900">
</p>

*Genkai* (限界) is Japanese for "limit". genkai reads the history that coding agents already keep on your machine. It shows what you used, what it would cost at API prices, and how close you are to each subscription limit. Nothing is uploaded and there is no telemetry.

- **One view across agents.** Claude Code, Codex, Grok Build, OpenCode, Antigravity, Pi and Muse Code.
- **API-equivalent cost.** Priced from LiteLLM's public price table, including cache reads and writes, 1-hour cache writes, long-context tiers and Fast / priority tiers.
- **Subscription limits.** 5-hour, weekly and monthly windows, with reset countdowns.
- **Two front ends.** A fast CLI with tables and `--json`, and an optional desktop panel.
- **Fast.** History is parsed in parallel; a week of logs takes about two seconds.

> Costs are what the same tokens would cost at API list prices. **They are not your subscription bill.**

## Contents

- [Supported agents](#supported-agents)
- [Install](#install)
- [CLI](#cli)
- [Desktop panel](#desktop-panel)
- [How it works](#how-it-works)
- [Privacy and network access](#privacy-and-network-access)
- [Configuration](#configuration)
- [Building from source](#building-from-source)
- [Adding an agent](#adding-an-agent)
- [Known limitations](#known-limitations)
- [Contributing](#contributing)
- [Acknowledgements](#acknowledgements)
- [License](#license)

## Supported agents

| Agent | Usage history | Subscription limits |
|---|---|---|
| Claude Code | `~/.claude/projects/**/*.jsonl` | 5-hour, weekly and model-scoped windows, plus extra usage |
| Codex | `~/.codex/sessions`, `archived_sessions` | 5-hour and weekly, from the latest snapshot in the session logs |
| Grok Build | `~/.grok/sessions/**/updates.jsonl` (real cost included) | n/a |
| OpenCode | `~/.local/share/opencode/opencode*.db` (SQLite, read-only) | OpenCode Go: 5-hour, weekly, monthly |
| Antigravity | `~/.gemini/antigravity*/conversations/*.db` | Per-group 5-hour and weekly, via `agy usage` |
| Pi | `~/.pi/agent/sessions/**/*.jsonl` | n/a |
| Muse Code | `~/.local/share/muse/sessions/**/*.jsonl` | n/a |
| Cursor | n/a (history lives on Cursor's servers) | Monthly Total / Auto / API plan usage |

Agents that aren't installed, or have nothing to show, are skipped. Run `genkai paths` to see the folders genkai reads on your machine.

## Install

genkai is a single binary. You need a recent stable [Rust toolchain](https://rustup.rs).

**CLI only:**

```sh
git clone <this-repository-url> genkai
cd genkai
cargo install --path .
```

**CLI and desktop panel:**

```sh
cargo install --path . --features app
```

The panel uses the system web view. Nothing else is bundled.

| Platform | Requirement |
|---|---|
| Windows 10/11 | WebView2, preinstalled on Windows 11 |
| macOS | Nothing extra (WKWebView) |
| Linux | `webkit2gtk-4.1` and GTK 3 development packages |

Node.js is **not** needed to install: the panel's UI is prebuilt into `src/app/index.html`.

## CLI

```sh
genkai                   # summary for the last 7 days, with limits
genkai daily -r 30d      # one row per day
genkai models            # cost and share per model
genkai sessions -n 20    # recent sessions with project, model and cache hit rate
genkai limits            # subscription windows and reset times
genkai prices claude     # prices in use, USD per 1M tokens
genkai export cost       # export costs as JSON
genkai paths             # where genkai reads data, config and price cache
genkai app               # open the desktop panel
```

| Command | Shows | Default range |
|---|---|---|
| `summary` (default) | Cost, tokens, cache hit, cache savings, providers, top models, daily trend, limits | 7d |
| `daily` | Usage per day, with a cost bar | 30d |
| `models` | Usage, cost and share per model | 30d |
| `sessions [-n N]` | Most recent sessions | 7d |
| `limits` | 5-hour / weekly / monthly windows | now |
| `prices [FILTER] [--refresh]` | The price table in use | |
| `export [all\|cost\|tokens\|limits]` | JSON with the requested sections | 7d for usage |
| `app [--html FILE] [--days N]` | Desktop panel, or a self-contained HTML snapshot | 90 days loaded |
| `paths` | Data folders, config file, price cache | |

Global flags work with every command:

| Flag | Meaning |
|---|---|
| `-r, --range` | `today`, `24h`, `7d`, `30d`, `90d`, `4w`, `3m`, `all` |
| `-p, --provider` | `claude`, `codex`, `grok`, `opencode`, `antigravity`, `pi`, `muse`, `cursor` (repeatable) |
| `--json` | Machine-readable output |
| `--offline` | No network: cached prices only, live limit checks skipped |
| `--no-color` | Plain output (`NO_COLOR` is honored too) |

### JSON export

```sh
genkai export all --offline
genkai export tokens -r 30d -p codex
genkai export --include cost,limits --output usage.json
```

Export writes to standard output by default. `--output` creates a new file and fails if that path already exists. Cost and token sections include totals and breakdowns by provider, model and time. Limits reflect the latest available subscription windows for the selected providers and are independent of the usage range.

The `prices --json` command reports USD per million tokens, including configured price overrides.

## Desktop panel

<p align="center">
  <img src="docs/screenshots/tokens.png" alt="genkai desktop panel, Tokens view" width="900">
</p>

`genkai app` opens a frameless window with its own title bar.

- **Ranges and filters:** 24h, 7 days, 30 days or 90 days, for one agent or all of them. Switching is instant: 90 days are loaded once.
- **Three views:**
  - **Cost** and **Tokens:** a daily chart, totals, cost by type and by speed, and a per-model or per-day breakdown.
  - **Limits:** a ring per window with reset countdowns.
- **JSON export.** Use **Export JSON** in the toolbar to download all sections, the current view, or a custom selection. Usage exports use the selected range and provider. The desktop app saves the JSON file in Downloads.
- **Glass theme:**
  - The window blurs whatever is behind it, using the Windows acrylic backdrop or macOS vibrancy.
  - Settings let you adjust the **Tint** and turn **Grain** on or off, or switch to **Solid**.
  - Settings are saved to `app.json` next to the config file.
- **Keys:** `C` / `T` / `L` switch views, `1`–`4` pick the range, `R` refreshes.

Without the `app` feature, `genkai app --html usage.html` writes the same panel as a single HTML file you can open in a browser. Its usage ranges stay anchored to the time it was generated, and **Export JSON** downloads from that snapshot.

## How it works

**Usage.** Each agent's logs are parsed into one common record:
- **Fields:** model, timestamp, uncached input, cache reads, cache writes, output and reasoning tokens.
- **Deduplication:** a request logged more than once is counted once:
  - **Claude:** one entry per message and request id; the largest count of each token type wins.
  - **Codex:** cumulative counters are checked against each request.
  - **History copied into forked sessions** is skipped.

**Cost.**
- **Price table:** LiteLLM's public price table, downloaded at most once a day and cached locally.
- **What's priced:** cache reads, cache writes (including the 1-hour rate) and long-context tiers. Fast / priority requests are priced at their own rates, and the surcharge is shown separately.
- **Reported costs:** where an agent records its own cost (Grok Build, Pi, OpenCode), that figure is used.
- **Unpriced models** are marked; you can price them yourself in the [config](#configuration).
- **Offline:** without the price table, genkai uses a small built-in table.

**Limits.**
- **Claude:** the usage endpoint that Claude Code itself uses, with the sign-in Claude Code already stored.
- **Codex:** the latest `rate_limits` snapshot Codex wrote to its session logs, which needs no network. If a window has reset since that snapshot, genkai says so.
- **Others:** see [Privacy and network access](#privacy-and-network-access).

## Privacy and network access

genkai has no telemetry and never uploads your history. It reads local files read-only and makes only these requests:

| Request | When | Credentials used |
|---|---|---|
| `raw.githubusercontent.com`: LiteLLM price table | At most once a day | None |
| `api.anthropic.com`: Claude usage | `limits`, `summary`, panel | Claude Code's stored sign-in (`~/.claude/.credentials.json`, or the macOS Keychain) |
| `api2.cursor.sh`: Cursor plan usage | Only if `CURSOR_API_KEY` or `CURSOR_AUTH_TOKEN` is set | That key or token |
| `opencode.ai`: OpenCode Go usage | Only if an OpenCode Go key exists | The key in OpenCode's `auth.json` or `OPENCODE_API_KEY` |
| `agy usage --json` | Antigravity limits | Runs Antigravity's own CLI locally |

`--offline` turns all of these off. Each credential goes only to the service that issued it, and genkai never prints or stores it. The Cursor app keeps its sign-in encrypted by the OS, and genkai deliberately doesn't read it.

## Configuration

The config file is optional. `genkai paths` shows where it lives: `%APPDATA%\genkai\config.json` on Windows, `~/.config/genkai/config.json` on Linux and `~/Library/Application Support/genkai/config.json` on macOS. Set `GENKAI_CONFIG` to point elsewhere.

```json
{
  "prices": {
    "codex-auto-review": { "input": 1.25, "output": 10, "cacheRead": 0.125 }
  },
  "modelMap": { "some-preview-id": "claude-sonnet-4-5" },
  "claudeDirs": ["~/.claude", "~/work-claude"],
  "codexDirs": ["~/.codex"]
}
```

- **`prices`:** USD per million tokens. These override the price table for that model.
- **`modelMap`:** merges an alias or preview id into another model's totals and pricing.
- **`claudeDirs` / `codexDirs`:** extra or alternative agent homes.

Agents also honor their usual environment variables: `CLAUDE_CONFIG_DIR`, `CODEX_HOME`, `GROK_HOME`, `OPENCODE_DATA_DIR`, `ANTIGRAVITY_DATA_DIR`, `PI_CODING_AGENT_DIR`, `PI_CODING_AGENT_SESSION_DIR` and `XDG_DATA_HOME`.

## Building from source

```sh
cargo build --release                  # CLI
cargo build --release --features app   # CLI + desktop panel
cargo test
```

The panel UI is a React app in `ui/`, built with Vite, Motion, Remix Icon, Figtree and Ubuntu Mono. It bundles into one self-contained file, `src/app/index.html`, which the binary embeds. After you change the UI:

```sh
cd ui
npm install
npm run build        # writes ../src/app/index.html
npm run dev          # live preview in a browser (no data until loaded by genkai)
```

To preview with real data, run `genkai app --html usage.html` and open the file.

<details>
<summary>Project layout</summary>

```
src/
  main.rs            CLI (clap): commands, ranges, output
  model.rs           Provider, UsageRecord, token totals
  scan.rs            finds history files, parses them in parallel, deduplicates
  providers/         one reader per agent (claude, codex, grok, opencode, antigravity, pi, muse)
  pricing.rs         LiteLLM price table, cache, tiers, cost by type
  limits.rs          Claude and Codex limits
  limits_extra.rs    Cursor, Antigravity and OpenCode Go limits
  report.rs          CLI tables and aggregation
  render.rs          terminal colors, tables, bars
  dashboard.rs       minute buckets for the panel
  app.rs             desktop window (tao + wry), glass backdrop, IPC
  app/index.html     built panel UI (generated from ui/)
ui/src/              React panel: App, data model, components
assets/              logo, Windows icon, window icon
build.rs             embeds the Windows icon
```

</details>

## Adding an agent

1. Add a variant to `Provider` in `src/model.rs`, with a label.
2. Add a reader in `src/providers/`:
   - `data_dirs()` returns the agent's history folders.
   - `parse_file()` turns one file into `Vec<UsageRecord>`.
   - Give every record a stable `dedupe_key` when the same request can be logged twice.
3. Wire both into `source_dirs` and `parse` in `src/scan.rs`.
4. If the agent publishes limits, return a `ProviderLimits` from `src/limits.rs`. Return `None` when it isn't set up.
5. Give it a color in `ui/src/data.ts` and rebuild the UI.

Pricing, aggregation, the CLI and the panel need no further changes.

## Known limitations

- Claude's usage endpoint is the one Claude Code uses, and it isn't a documented public API, so it may change.
- Codex limits are only as fresh as your last Codex turn.
- Antigravity limits need Antigravity 1.5.22 or newer, with `agy` on your `PATH`.
- Cursor limits need `CURSOR_API_KEY` or `CURSOR_AUTH_TOKEN`.
- On Windows 11 the acrylic blur shows only while the window is active, like Windows Terminal's default. Dragging or resizing a blurred window can feel slower on some builds.
- On Linux the Glass theme is tinted but not blurred.
- Muse Code limits are only reported inside live sessions, so genkai doesn't show them.

## Contributing

Issues and pull requests are welcome. Before you open a pull request:

```sh
cargo fmt
cargo clippy --features app
cargo test
cd ui && npx tsc --noEmit -p . && npm run build
```

Commit the rebuilt `src/app/index.html` with any UI change, so `cargo install` keeps working without Node. Never include real tokens, keys or session logs in issues, tests or fixtures; write small synthetic lines like the tests in `src/providers/`.

## Acknowledgements

- The log formats, deduplication rules, Antigravity protobuf layout and model-id table come from [t3code](https://github.com/pingdotgg/t3code)'s usage service, which is MIT-licensed. See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
- Prices come from [LiteLLM](https://github.com/BerriAI/litellm)'s `model_prices_and_context_window.json`.
- The panel bundles the fonts Figtree and Ubuntu Mono and the Remix Icon set. Their licenses are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
- genkai isn't affiliated with or endorsed by Anthropic, OpenAI, xAI, Google, Cursor, OpenCode, or the makers of Pi or Muse Code. Product names are used only to say which tools genkai reads.

## License

[MIT](LICENSE)
