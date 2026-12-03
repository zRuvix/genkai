import { motion, useInView, useReducedMotion } from "motion/react";
import { useRef } from "react";
import { ago, int, pct, providerColor, type DashboardData } from "../data";
import { EASE, FILL } from "./motion";

const tone = (p: number) => (p >= 80 ? "var(--bad)" : p >= 50 ? "var(--warn)" : "var(--good)");

/**
 * Footer word: 限界 (genkai, "limit"). A centered wordmark that is also a meter: it fills
 * from the bottom to the most-used subscription window right now.
 */
export function Footer({ data, canRefresh }: { data: DashboardData; canRefresh: boolean }) {
  const reduce = useReducedMotion();
  const ref = useRef<HTMLDivElement>(null);
  const seen = useInView(ref, { once: true, amount: 0.3 });
  const show = reduce || seen;

  const windows = data.limits.flatMap((l) => l.windows.map((w) => ({ w, provider: l.provider })));
  const top = [...windows].sort((a, b) => b.w.usedPercent - a.w.usedPercent)[0];
  const level = top ? top.w.usedPercent : 0;
  const providerIndex = top ? data.providers.findIndex((p) => p.id === top.provider) : -1;
  const providerLabel = providerIndex >= 0 ? data.providers[providerIndex].label : "";
  const rise = (delay: number) => (reduce ? { duration: 0 } : { duration: 0.9, ease: EASE, delay });

  return (
    <footer className="foot" ref={ref}>
      <div className="foot-mark">
        <div className="wordmark" lang="ja" aria-label={`限界, highest limit in use: ${pct(level)}`}>
          {["限", "界"].map((ch, i) => (
            <span className="glyph" key={ch} aria-hidden>
              <motion.span
                className="base"
                initial={reduce ? false : { y: "40%", opacity: 0, filter: "blur(8px)" }}
                animate={show ? { y: "0%", opacity: 1, filter: "blur(0px)" } : undefined}
                transition={rise(i * 0.12)}
              >
                {ch}
              </motion.span>
              <motion.span
                className="fill"
                initial={reduce ? false : { clipPath: "inset(100% 0 0 0)" }}
                animate={{ clipPath: `inset(${show ? 100 - level : 100}% 0 0 0)` }}
                transition={reduce ? { duration: 0 } : { duration: 1.6, ease: EASE, delay: 0.5 + i * 0.12 }}
              >
                {ch}
              </motion.span>
            </span>
          ))}
        </div>

        <motion.div className="foot-reading" initial={reduce ? false : { opacity: 0, y: 10 }} animate={show ? { opacity: 1, y: 0 } : undefined} transition={rise(0.35)}>
          <span className="romaji">genkai</span>
          <span className="sep" aria-hidden />
          <span className="meaning">limit</span>
        </motion.div>

        {top && (
          <motion.div className="foot-meter" initial={reduce ? false : { opacity: 0, y: 10 }} animate={show ? { opacity: 1, y: 0 } : undefined} transition={rise(0.5)}>
            <span className="pdot" style={{ background: providerColor(top.provider, providerIndex) }} />
            <span>{providerLabel} · {top.w.label}</span>
            <span className="track">
              <motion.i
                style={{ background: tone(level) }}
                initial={reduce ? false : { width: 0 }}
                animate={{ width: show ? `${level}%` : 0 }}
                transition={reduce ? { duration: 0 } : { ...FILL, delay: 0.7 }}
              />
            </span>
            <b className="num">{pct(level)}</b>
          </motion.div>
        )}
      </div>

      <div className="foot-meta">
        <span>Prices: {data.priceSource}</span>
        <span>{int(data.filesScanned)} files read · updated {ago(data.generatedAt)}</span>
        {data.unpricedModels.length > 0 && <span>No price for {data.unpricedModels.join(", ")}</span>}
        <span><kbd>C</kbd> <kbd>T</kbd> <kbd>L</kbd> views · <kbd>1</kbd>–<kbd>4</kbd> range{canRefresh ? <> · <kbd>R</kbd> refresh</> : null}</span>
      </div>
    </footer>
  );
}
