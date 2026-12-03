import { motion, useReducedMotion } from "motion/react";
import { int, pct, providerColor, tokens, usd, type Computed, type DashboardData, type Metric } from "../data";
import { FILL } from "./motion";

export function Providers({ data, r, metric, provider }: { data: DashboardData; r: Computed; metric: Metric; provider: string }) {
  const reduce = useReducedMotion();
  const total = r.total[metric];
  const rows = data.providers
    .map((p, i) => ({ p, i, sums: r.byProvider[i], sessions: r.providerSessions[i] }))
    // A provider with nothing in this range (or limits only, like Cursor) has no row here.
    .filter((x) => (provider === "all" || x.p.id === provider) && x.sums.requests > 0)
    .sort((a, b) => b.sums[metric] - a.sums[metric]);
  if (!rows.length) return <div className="empty">No usage in this range.</div>;
  const models = r.byModel.filter((m) => m.requests > 0).sort((a, b) => b[metric] - a[metric]).slice(0, 4);
  return (
    <>
    <div className="plist">
      {rows.map(({ p, i, sums, sessions }) => {
        const share = total > 0 ? sums[metric] / total : 0;
        const color = providerColor(p.id, i);
        return (
          <div className="prow" key={p.id}>
            <span className="pdot" style={{ background: color }} />
            <div className="pname">{p.label}<small>{int(sessions)} session{sessions === 1 ? "" : "s"}</small></div>
            <div className="pval">{metric === "cost" ? usd(sums.cost) : tokens(sums.tokens)}</div>
            <div className="pbar">
              <motion.i style={{ background: color }} initial={reduce ? false : { width: 0 }} animate={{ width: `${share * 100}%` }} transition={reduce ? { duration: 0 } : FILL} />
            </div>
            <div className="pmeta">
              <span>{pct(share * 100)} of {metric}</span>
              <span>·</span>
              <span>{metric === "cost" ? `${tokens(sums.tokens)} tokens` : usd(sums.cost)}</span>
              {metric === "cost" && sums.unpriced > 0 && <span className="badge">{int(sums.unpriced)} unpriced</span>}
            </div>
          </div>
        );
      })}
    </div>
    {models.length > 0 && (
      <div className="mini">
        <h3>Top models</h3>
        {models.map((m) => (
          <div className="mini-row" key={`${m.model}:${m.provider}`}>
            <span className="pdot" style={{ background: providerColor(data.providers[m.provider].id, m.provider) }} />
            <span className="mini-name">{m.model}</span>
            <span className="num">{metric === "cost" ? usd(m.cost) : tokens(m.tokens)}</span>
          </div>
        ))}
      </div>
    )}
    </>
  );
}
