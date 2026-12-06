# Changelog

## [0.2.0] - 2026-12-06

### Added

- Export API-equivalent costs, token usage, and subscription limits as JSON with `genkai export`. Export all sections, one section, or a combination with `--include`. Use `--output` to save to a file. [CLI examples](README.md#json-export)
- Download JSON from the desktop panel and standalone HTML snapshots. Choose all sections, the current view, or individual sections. Usage exports follow the selected provider and time range. [Desktop panel](README.md#desktop-panel)

### Changed

- The **Export JSON** dialog has a softly blurred dashboard behind it, a flat dim layer, and a grain texture that follows the Glass theme's Grain setting.
- `genkai prices --json` now reports prices in USD per million tokens. Both price listings include configured overrides.

### Fixed

- Usage shortly after midnight appears on the correct day in time zones with fractional-hour offsets.
- Saved HTML snapshots keep their usage ranges anchored to the export date.
- Codex subscription limits use the newest recorded snapshot timestamp, even when an older log file was modified more recently.
- `sessions --json` respects `-n` and preserves the case of session IDs.
- Oversized `--range` and `app --days` values return a validation error.
