import {
  RiCoinsFill, RiDashboard3Fill, RiDatabase2Fill, RiFlashlightFill, RiInformationFill,
  RiLineChartFill, RiMoneyDollarCircleFill, RiPieChart2Fill, RiSparkling2Fill, RiStackFill, RiTimerFlashFill, RiUserFill,
} from "@remixicon/react";
import { AnimatePresence, MotionConfig, motion } from "motion/react";
import { useEffect, useMemo, useState, type ReactNode } from "react";
import { AnimatedNumber } from "./components/AnimatedNumber";
import { AreaChart } from "./components/AreaChart";
import { Breakdown } from "./components/Breakdown";
import { Dropdown } from "./components/Dropdown";
import { ExportButton } from "./components/ExportButton";
import { Footer } from "./components/Footer";
import { Limits } from "./components/Limits";
import { EASE } from "./components/motion";
import { Providers } from "./components/Providers";
import { RefreshButton } from "./components/RefreshButton";
import { Segmented } from "./components/Segmented";
import { StackCard } from "./components/StackCard";
import { compute, int, pct, providerColor, tokens, usd, usdAxis, type DashboardData, type Range, type View } from "./data";
import { SettingsButton } from "./components/Settings";
import { WindowControls } from "./components/WindowControls";
import { canRefresh, hostInfo, requestData, updateSettings, useHost, windowCommand } from "./store";
import logo from "./assets/logo.png";

const RANGES: { value: Range; label: string }[] = [
  { value: "24h", label: "24h" }, { value: "7d", label: "7 days" }, { value: "30d", label: "30 days" }, { value: "90d", label: "90 days" },
];
const VIEWS: { value: View; label: string; icon: ReactNode }[] = [
  { value: "cost", label: "Cost", icon: <RiMoneyDollarCircleFill size={16} /> },
  { value: "tokens", label: "Tokens", icon: <RiStackFill size={16} /> },
  { value: "limits", label: "Limits", icon: <RiTimerFlashFill size={16} /> },
];
const TYPE_COLORS = ["#8a877f", "#3a3935", "#bdb9b0", "#efece6", "#5d5b55"];
const SPEED_COLORS = ["#3a3935", "#f2c14e", "#e8774f"];

export function App() {
  const host = useHost();
  const [range, setRange] = useState<Range>("30d");
  const [view, setView] = useState<View>("cost");
  const [provider, setProvider] = useState("all");
  const [, tick] = useState(0);

  useEffect(() => { if (!host.data) requestData("ready"); }, []); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => { const t = setInterval(() => tick((n) => n + 1), 60_000); return () => clearInterval(t); }, []);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      if ((e.target as HTMLElement).closest("[role=listbox], dialog, input, textarea")) return;
      const k = e.key.toLowerCase();
      const v = ({ c: "cost", t: "tokens", l: "limits" } as Record<string, View>)[k];
      if (v) setView(v);
      else if (["1", "2", "3", "4"].includes(k)) { setRange(RANGES[Number(k) - 1].value); setView((cur) => (cur === "limits" ? "cost" : cur)); }
      else if (k === "r" && canRefresh()) requestData("refresh");
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const data = host.data;
  const providerOptions = useMemo(() => [
    { value: "all", label: "All providers", meta: data ? `${data.providers.length}` : undefined },
    ...(data?.providers ?? []).map((p, i) => ({ value: p.id, label: p.label, swatch: providerColor(p.id, i) })),
  ], [data]);

  return (
    <MotionConfig reducedMotion="user">
      <div className="grain" aria-hidden />
      <header
        className="topbar"
        data-frameless={hostInfo?.frameless ? "true" : undefined}
        onPointerDown={(e) => { if (hostInfo?.frameless && e.button === 0 && isDragArea(e.target)) windowCommand("drag"); }}
      >
        <div className="brand"><img className="logo" src={logo} alt="" width={30} height={30} />genkai</div>
        <Dropdown label="Provider" value={provider} options={providerOptions} onChange={setProvider} />
        <div className="spacer" />
        <Segmented id="range" label="Range" value={range} onChange={setRange} options={RANGES} disabled={view === "limits"} />
        <Segmented id="view" label="View" value={view} onChange={setView} options={VIEWS} />
        <ExportButton data={data} range={range} provider={provider} view={view} exporting={host.exporting} result={host.exportResult} />
        <SettingsButton settings={host.settings} onChange={updateSettings} />
        <RefreshButton loading={host.loading} loads={host.loads} hidden={!canRefresh()} onRefresh={() => requestData("refresh")} />
        {hostInfo?.frameless && <WindowControls />}
      </header>
      <main className="shell">
        {!data ? (
          host.error ? <div className="empty">{host.error}</div> : (
            <div className="loading" role="status">Reading your history<div className="meter-load"><i /></div></div>
          )
        ) : (
          <AnimatePresence mode="wait">
            <motion.div
              key={view}
              initial={{ opacity: 0, y: 18, filter: "blur(6px)" }}
              animate={{ opacity: 1, y: 0, filter: "blur(0px)" }}
              exit={{ opacity: 0, y: -8, filter: "blur(4px)", transition: { duration: 0.18 } }}
              transition={{ duration: 0.6, ease: EASE }}
            >
              {view === "limits" ? <Limits data={data} provider={provider} /> : <Usage data={data} range={range} view={view} provider={provider} />}
              <Footer data={data} canRefresh={canRefresh()} />
            </motion.div>
          </AnimatePresence>
        )}
      </main>
    </MotionConfig>
  );
}

/** Empty title-bar space moves the window; controls inside it keep their clicks. */
function isDragArea(target: EventTarget) {
  return !(target as HTMLElement).closest("button, dialog, [role=listbox], [role=group], [role=dialog], .dd-panel, a, input");
}

function Usage({ data, range, view, provider }: { data: DashboardData; range: Range; view: View; provider: string }) {
  const r = useMemo(() => compute(data, range, provider), [data, range, provider]);
  const metric = view === "tokens" ? "tokens" : "cost";
  const isCost = metric === "cost";
  const fmt = isCost ? usd : tokens;
  const t = r.total;
  const prompt = t.input + t.cacheRead + t.cacheWrite;
  const series = data.providers
    .map((p, i) => ({ key: p.id, label: p.label, color: providerColor(p.id, i), values: r.series[i].map((s) => s[metric]) }))
    .filter((s) => provider === "all" || s.key === provider);

  const typeParts = isCost
    ? ["Input", "Cache read", "Cache write", "Output", "Other"].map((label, i) => ({ label, value: r.costType[i], color: TYPE_COLORS[i] })).filter((p) => p.label !== "Other" || p.value > 0.005)
    : ["Uncached input", "Cache read", "Cache write", "Output"].map((label, i) => ({ label, value: r.tokenType[i], color: TYPE_COLORS[i] }));
  const speeds = isCost ? r.speedCost : r.speedTokens;
  const speedParts = ["Standard", "Fast", "Ultrafast"].map((label, i) => ({ label, value: speeds[i], color: SPEED_COLORS[i] })).filter((p, i) => i === 0 || p.value > 0);

  return (
    <div className="grid">
      <section className="card span-8 card-fill">
        <div className="hero">
          <AnimatedNumber className="hero-value" value={t[metric]} format={fmt} />
          <div className="hero-sub">
            {int(r.sessions)} sessions · {isCost ? "API estimate" : `${int(t.requests)} requests`}
            <span className="tip" tabIndex={0} aria-label="About this number">
              <RiInformationFill size={16} />
              <span className="tip-body" role="tooltip">{isCost ? "What these tokens would cost at API list prices. Not your subscription bill." : "Input, cached input, cache writes and output, summed."}</span>
            </span>
          </div>
        </div>
        <div className="card-head">
          <span className="icon"><RiLineChartFill size={18} /></span>
          <h2>{r.win.hourly ? "Hourly" : "Daily"} {metric}</h2>
          <div className="legend-inline">
            {series.filter((s) => s.values.some((v) => v > 0)).map((s) => <span key={s.key}><i className="pdot" style={{ background: s.color }} />{s.label}</span>)}
          </div>
        </div>
        <AreaChart series={series} slots={r.win.slots} format={fmt} axisFormat={isCost ? usdAxis : tokens} drawKey={`${range}:${metric}:${provider}`} />
      </section>

      <section className="card span-4">
        <div className="card-head"><span className="icon"><RiUserFill size={18} /></span><h2>Providers</h2></div>
        <Providers data={data} r={r} metric={metric} provider={provider} />
      </section>

      <div className="span-12 stats">
        <Stat icon={<RiDatabase2Fill size={15} />} label="Processed tokens" value={t.tokens} format={tokens} />
        <Stat icon={<RiSparkling2Fill size={15} />} label="Cached input" value={t.cacheRead} format={tokens} />
        <Stat icon={<RiDashboard3Fill size={15} />} label="Uncached input" value={t.input + t.cacheWrite} format={tokens} />
        <Stat icon={<RiStackFill size={15} />} label="Output" value={t.output} format={tokens} />
        {isCost
          ? <Stat icon={<RiCoinsFill size={15} />} label="Cache savings" value={t.savings} format={usd} />
          : <Stat icon={<RiCoinsFill size={15} />} label="Cache hit rate" value={prompt ? (t.cacheRead / prompt) * 100 : 0} format={pct} />}
      </div>

      <StackCard title={`${isCost ? "Cost" : "Tokens"} by type`} icon={<RiPieChart2Fill size={18} />} parts={typeParts} format={fmt} />
      <StackCard
        title={`${isCost ? "Cost" : "Tokens"} by speed`}
        icon={<RiFlashlightFill size={18} />}
        aside={isCost ? <>Premium <b className="num">{usd(t.premium)}</b></> : undefined}
        parts={speedParts}
        format={fmt}
      />
      <Breakdown data={data} r={r} metric={metric} />
    </div>
  );
}

function Stat({ icon, label, value, format }: { icon: ReactNode; label: string; value: number; format: (v: number) => string }) {
  return (
    <div className="stat">
      <label>{icon}{label}</label>
      <AnimatedNumber className="value" value={value} format={format} />
    </div>
  );
}
