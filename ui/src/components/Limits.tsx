import { RiErrorWarningFill, RiHistoryFill } from "@remixicon/react";
import { motion, useReducedMotion } from "motion/react";
import { ago, pct, providerColor, until, type DashboardData, type LimitWindow } from "../data";
import { EASE } from "./motion";

const tone = (p: number) => (p >= 80 ? "var(--bad)" : p >= 50 ? "var(--warn)" : "var(--good)");

function Ring({ value, delay }: { value: number; delay: number }) {
  const reduce = useReducedMotion();
  const R = 28, C = 2 * Math.PI * R;
  return (
    <div className="ring">
      <svg viewBox="0 0 66 66">
        <circle cx="33" cy="33" r={R} fill="none" stroke="var(--surface-3)" strokeWidth="6" />
        <motion.circle
          cx="33" cy="33" r={R} fill="none" stroke={tone(value)} strokeWidth="6" strokeLinecap="round"
          strokeDasharray={C}
          initial={reduce ? false : { strokeDashoffset: C }}
          animate={{ strokeDashoffset: C * (1 - Math.min(100, Math.max(0, value)) / 100) }}
          transition={reduce ? { duration: 0 } : { duration: 1.1, ease: EASE, delay }}
        />
      </svg>
      <span className="pct">{pct(value)}</span>
    </div>
  );
}

function resetLine(w: LimitWindow) {
  if (w.resetSinceSnapshot) return "Reset since this snapshot";
  if (!w.resetsAt) return "";
  const at = new Date(w.resetsAt).toLocaleString([], { weekday: "short", hour: "numeric", minute: "2-digit" });
  return `Resets ${until(w.resetsAt)} · ${at}`;
}

export function Limits({ data, provider }: { data: DashboardData; provider: string }) {
  const reduce = useReducedMotion();
  const list = data.limits.filter((l) => provider === "all" || l.provider === provider);
  if (!list.length) return <div className="empty">No limits for this provider.</div>;
  return (
    <div className="lgrid">
      {list.map((l, k) => {
        const idx = data.providers.findIndex((p) => p.id === l.provider);
        const label = data.providers[idx]?.label ?? l.provider;
        return (
          <motion.section
            key={l.provider}
            className="card"
            initial={reduce ? false : { opacity: 0, y: 22, filter: "blur(6px)" }}
            animate={{ opacity: 1, y: 0, filter: "blur(0px)" }}
            transition={{ duration: 0.8, ease: EASE, delay: k * 0.08 }}
          >
            <div className="lcard-head">
              <span className="pdot" style={{ background: providerColor(l.provider, idx) }} />
              <b>{label}</b>
              {l.plan && <span className="plan">{l.plan}</span>}
              {l.checkedAt && <small>checked {ago(l.checkedAt)}</small>}
            </div>
            {l.error ? (
              <div className="lerr"><RiErrorWarningFill size={18} style={{ flex: "none" }} />{l.error}</div>
            ) : (
              <div className="windows">
                {l.windows.map((w, i) => (
                  <div className="window" key={w.id}>
                    <Ring value={w.usedPercent} delay={0.2 + i * 0.1} />
                    <div><b>{w.label}</b><small>{pct(100 - w.usedPercent)} left</small><small>{resetLine(w)}</small></div>
                  </div>
                ))}
                {l.windows.length === 0 && <div className="lnote">No windows reported.</div>}
              </div>
            )}
            {l.notes.map((n) => <div className="lnote" key={n}>{n}</div>)}
            {l.provider === "codex" && !l.error && <div className="lnote"><RiHistoryFill size={15} />From Codex's latest session log; refreshes when you use Codex.</div>}
          </motion.section>
        );
      })}
    </div>
  );
}
