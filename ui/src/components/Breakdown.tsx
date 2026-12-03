import { RiTableFill } from "@remixicon/react";
import { motion, useReducedMotion } from "motion/react";
import { useState } from "react";
import { int, pct, providerColor, tokens, usd, type Computed, type DashboardData, type Metric } from "../data";
import { FILL } from "./motion";
import { Segmented } from "./Segmented";

function Share({ value, total }: { value: number; total: number }) {
  const reduce = useReducedMotion();
  const share = total > 0 ? value / total : 0;
  return (
    <span className="share">
      <span className="track"><motion.i initial={reduce ? false : { width: 0 }} animate={{ width: `${share * 100}%` }} transition={reduce ? { duration: 0 } : FILL} /></span>
      <span className="num">{pct(share * 100)}</span>
    </span>
  );
}

export function Breakdown({ data, r, metric }: { data: DashboardData; r: Computed; metric: Metric }) {
  const [by, setBy] = useState<"model" | "day">("model");
  const total = r.total[metric];
  return (
    <section className="card span-12">
      <div className="card-head">
        <span className="icon"><RiTableFill size={18} /></span>
        <h2>Breakdown</h2>
        <span className="aside">
          <Segmented id="breakdown" label="Group by" value={by} onChange={setBy}
            options={[{ value: "model", label: "Model" }, { value: "day", label: r.win.hourly ? "Hour" : "Day" }]} />
        </span>
      </div>
      {by === "model" ? <ModelTable data={data} r={r} metric={metric} total={total} /> : <DayTable r={r} metric={metric} total={total} />}
    </section>
  );
}

function ModelTable({ data, r, metric, total }: { data: DashboardData; r: Computed; metric: Metric; total: number }) {
  const rows = r.byModel.filter((m) => m.requests > 0).sort((a, b) => b[metric] - a[metric] || b.tokens - a.tokens);
  if (!rows.length) return <div className="empty">No usage in this range.</div>;
  return (
    <table className="table">
      <thead><tr><th className="idx">#</th><th>Model</th><th className="r">Requests</th><th className="r">Cost</th><th className="r">Share</th><th className="r">Tokens</th></tr></thead>
      <tbody>
        {rows.map((m, i) => (
          <tr key={`${m.model}:${m.provider}`}>
            <td className="idx">{i + 1}</td>
            <td>
              <span className="model">
                <span className="pdot" style={{ background: providerColor(data.providers[m.provider].id, m.provider) }} />
                {m.model}<small>{data.providers[m.provider].label}</small>
                {m.unpriced > 0 && <span className="badge">no price</span>}
              </span>
            </td>
            <td className="r num">{int(m.requests)}</td>
            <td className="r num">{usd(m.cost)}</td>
            <td className="r"><Share value={m[metric]} total={total} /></td>
            <td className="r num">{tokens(m.tokens)}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function DayTable({ r, metric, total }: { r: Computed; metric: Metric; total: number }) {
  const rows = r.win.slots.map((s, i) => ({ s, x: r.bySlot[i] })).filter((row) => row.x.requests > 0).reverse();
  if (!rows.length) return <div className="empty">No usage in this range.</div>;
  return (
    <table className="table">
      <thead><tr><th>{r.win.hourly ? "Hour" : "Date"}</th><th className="r">Requests</th><th className="r">Cache hit</th><th className="r">Cost</th><th className="r">Share</th><th className="r">Tokens</th></tr></thead>
      <tbody>
        {rows.map(({ s, x }) => {
          const prompt = x.input + x.cacheRead + x.cacheWrite;
          return (
            <tr key={s.ms}>
              <td>{s.long}</td>
              <td className="r num">{int(x.requests)}</td>
              <td className="r num">{prompt ? pct((x.cacheRead / prompt) * 100) : "–"}</td>
              <td className="r num">{usd(x.cost)}</td>
              <td className="r"><Share value={x[metric]} total={total} /></td>
              <td className="r num">{tokens(x.tokens)}</td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}
