// Data contract with the Rust side (src/dashboard.rs) and the aggregation the views read.

export interface ProviderInfo { id: string; label: string }
export interface LimitWindow {
  id: string;
  label: string;
  usedPercent: number;
  resetsAt: string | null;
  windowMinutes: number | null;
  resetSinceSnapshot: boolean;
}
export interface ProviderLimits {
  provider: string;
  plan: string | null;
  source: string;
  checkedAt: string | null;
  windows: LimitWindow[];
  notes: string[];
  error: string | null;
}
export interface DashboardData {
  generatedAt: string;
  days: number;
  priceSource: string;
  providers: ProviderInfo[];
  models: string[];
  bucketColumns: string[];
  buckets: number[][];
  sessionMinutes: [number, number, number][];
  limits: ProviderLimits[];
  unpricedModels: string[];
  filesScanned: number;
}

export type Range = "24h" | "7d" | "30d" | "90d";
export type View = "cost" | "tokens" | "limits";
export type Metric = "cost" | "tokens";

export const PROVIDER_COLORS: Record<string, string> = {
  claude: "#e8774f",
  codex: "#e9e6df",
  grok: "#9fb3c8",
  opencode: "#7fd49b",
  antigravity: "#6ea8fe",
  pi: "#f2c14e",
  muse: "#f59ac0",
  cursor: "#c4b5a0",
};
const EXTRA = ["#8fb8ff", "#7fd49b", "#f2c14e", "#f59ac0"];
export const providerColor = (id: string, index: number) => PROVIDER_COLORS[id] ?? EXTRA[index % EXTRA.length];

export interface Sums {
  cost: number; tokens: number;
  input: number; cacheRead: number; cacheWrite: number; output: number; reasoning: number;
  requests: number; unpriced: number; savings: number; premium: number;
}
const empty = (): Sums => ({ cost: 0, tokens: 0, input: 0, cacheRead: 0, cacheWrite: 0, output: 0, reasoning: 0, requests: 0, unpriced: 0, savings: 0, premium: 0 });

export interface Slot { ms: number; label: string; long: string }
export interface Window { slots: Slot[]; slotOf: (minute: number) => number; hourly: boolean }

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const startOfDay = (ms: number) => { const d = new Date(ms); d.setHours(0, 0, 0, 0); return d.getTime(); };

export function windowFor(range: Range, asOf: number): Window {
  const nowHour = Math.floor(asOf / 3_600_000);
  if (range === "24h") {
    const startHour = nowHour - 23;
    const slots = Array.from({ length: 24 }, (_, i) => {
      const d = new Date((startHour + i) * 3_600_000);
      return { ms: d.getTime(), label: d.toLocaleTimeString([], { hour: "numeric", minute: d.getMinutes() ? "2-digit" : undefined }), long: d.toLocaleString([], { weekday: "short", hour: "numeric", minute: "2-digit" }) };
    });
    return { slots, slotOf: (minute) => Math.floor(minute / 60) - startHour, hourly: true };
  }
  const days = { "7d": 7, "30d": 30, "90d": 90 }[range];
  const first = new Date(startOfDay(asOf));
  first.setDate(first.getDate() - (days - 1));
  const firstMs = first.getTime();
  const slots = Array.from({ length: days }, (_, i) => {
    const d = new Date(firstMs);
    d.setDate(d.getDate() + i);
    return { ms: d.getTime(), label: `${MONTHS[d.getMonth()]} ${d.getDate()}`, long: d.toLocaleDateString([], { weekday: "short", month: "short", day: "numeric", year: "numeric" }) };
  });
  return {
    slots,
    slotOf: (minute) => Math.round((startOfDay(minute * 60_000) - firstMs) / 86_400_000),
    hourly: false,
  };
}

export interface ModelRow extends Sums { model: string; provider: number }
export interface Computed {
  win: Window;
  total: Sums;
  byProvider: Sums[];
  byModel: ModelRow[];
  bySlot: Sums[];
  series: { cost: number; tokens: number }[][];
  costType: number[];
  tokenType: number[];
  speedCost: number[];
  speedTokens: number[];
  sessions: number;
  providerSessions: number[];
}

export function compute(d: DashboardData, range: Range, provider: string): Computed {
  const C = Object.fromEntries(d.bucketColumns.map((c, i) => [c, i])) as Record<string, number>;
  const asOf = Date.parse(d.generatedAt);
  const win = windowFor(range, asOf);
  const endMinute = Math.floor(asOf / 60_000);
  const ok = (p: number) => provider === "all" || d.providers[p]?.id === provider;
  const slotFor = (minute: number) => {
    const slot = win.slotOf(minute);
    return minute <= endMinute && slot >= 0 && slot < win.slots.length ? slot : -1;
  };

  const total = empty();
  const byProvider = d.providers.map(empty);
  const bySlot = win.slots.map(empty);
  const byModel = new Map<string, ModelRow>();
  const series = d.providers.map(() => win.slots.map(() => ({ cost: 0, tokens: 0 })));
  const costType = [0, 0, 0, 0, 0];
  const tokenType = [0, 0, 0, 0];
  const speedCost = [0, 0, 0];
  const speedTokens = [0, 0, 0];

  const add = (s: Sums, b: number[], cost: number, tok: number) => {
    s.cost += cost; s.tokens += tok;
    s.input += b[C.input]; s.cacheRead += b[C.cacheRead]; s.cacheWrite += b[C.cacheWrite]; s.output += b[C.output];
    s.reasoning += b[C.reasoning];
    s.requests += b[C.requests]; s.unpriced += b[C.unpriced]; s.savings += b[C.savings]; s.premium += b[C.premium];
  };

  for (const b of d.buckets) {
    const p = b[C.provider], slot = slotFor(b[C.minute]);
    if (slot < 0 || !ok(p)) continue;
    const types = [b[C.costInput], b[C.costCacheRead], b[C.costCacheWrite], b[C.costOutput], b[C.costOther]];
    const cost = types.reduce((a, v) => a + v, 0);
    const toks = [b[C.input], b[C.cacheRead], b[C.cacheWrite], b[C.output]];
    const tok = toks.reduce((a, v) => a + v, 0);
    add(total, b, cost, tok);
    add(byProvider[p], b, cost, tok);
    add(bySlot[slot], b, cost, tok);
    const key = `${b[C.model]}:${p}`;
    if (!byModel.has(key)) byModel.set(key, { model: d.models[b[C.model]], provider: p, ...empty() });
    add(byModel.get(key)!, b, cost, tok);
    series[p][slot].cost += cost;
    series[p][slot].tokens += tok;
    types.forEach((v, i) => (costType[i] += v));
    toks.forEach((v, i) => (tokenType[i] += v));
    speedCost[b[C.speed]] += cost;
    speedTokens[b[C.speed]] += tok;
  }

  const sessions = new Set<string>();
  const providerSessions = d.providers.map(() => new Set<number>());
  for (const [minute, p, s] of d.sessionMinutes) {
    if (slotFor(minute) < 0 || !ok(p)) continue;
    sessions.add(`${p}:${s}`);
    providerSessions[p].add(s);
  }

  return {
    win, total, byProvider, bySlot, series, costType, tokenType, speedCost, speedTokens,
    byModel: [...byModel.values()],
    sessions: sessions.size,
    providerSessions: providerSessions.map((s) => s.size),
  };
}

// ---------------------------------------------------------------- formatting

export const usd = (v: number) => {
  if (!v) return "$0.00";
  if (Math.abs(v) < 0.01) return "<$0.01";
  return "$" + v.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
};
export const usdAxis = (v: number) => (v >= 1000 ? `$${(v / 1000).toFixed(v >= 10_000 ? 0 : 1)}K` : `$${v.toFixed(v >= 10 ? 0 : 2)}`);
export function tokens(n: number) {
  for (const [size, unit] of [[1e12, "T"], [1e9, "B"], [1e6, "M"], [1e3, "K"]] as const) {
    if (n >= size) {
      const v = n / size;
      return (v >= 100 ? v.toFixed(0) : v >= 10 ? v.toFixed(1) : v.toFixed(2)) + unit;
    }
  }
  return String(Math.round(n));
}
export const pct = (v: number) => (v >= 10 || v === 0 ? v.toFixed(0) : v.toFixed(1)) + "%";
export const int = (n: number) => Math.round(n).toLocaleString("en-US");
export function durationWords(ms: number) {
  const s = Math.max(0, Math.round(ms / 1000));
  const d = Math.floor(s / 86400), h = Math.floor((s % 86400) / 3600), m = Math.floor((s % 3600) / 60);
  if (d > 0) return `${d}d ${h}h`;
  if (h > 0) return `${h}h ${m}m`;
  return `${Math.max(1, m)}m`;
}
export const ago = (iso: string) => { const ms = Date.now() - Date.parse(iso); return ms < 60_000 ? "just now" : `${durationWords(ms)} ago`; };
export const until = (iso: string) => { const ms = Date.parse(iso) - Date.now(); return ms <= 0 ? "now" : `in ${durationWords(ms)}`; };
