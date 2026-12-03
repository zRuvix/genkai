import { motion, useReducedMotion } from "motion/react";
import type { ReactNode } from "react";
import { FILL } from "./motion";

export interface Part { label: string; value: number; color: string }

/** A card with one proportional bar and its legend. */
export function StackCard({ title, icon, aside, parts, format }: { title: string; icon: ReactNode; aside?: ReactNode; parts: Part[]; format: (v: number) => string }) {
  const reduce = useReducedMotion();
  const sum = parts.reduce((a, p) => a + p.value, 0);
  const visible = parts.filter((p) => p.value > 0);
  return (
    <section className="card span-6">
      <div className="card-head"><span className="icon">{icon}</span><h2>{title}</h2>{aside && <span className="aside">{aside}</span>}</div>
      <div className="stack">
        {sum <= 0 && <i style={{ flex: 1, background: "var(--surface-2)" }} />}
        {visible.map((p) => (
          <motion.i
            key={p.label}
            title={p.label}
            style={{ background: p.color }}
            initial={reduce ? false : { flexGrow: 0 }}
            animate={{ flexGrow: p.value / sum }}
            transition={reduce ? { duration: 0 } : FILL}
          />
        ))}
      </div>
      <div className="legend">
        {parts.map((p) => (
          <div key={p.label}><span className="sw" style={{ background: p.color }} />{p.label}<b>{format(p.value)}</b></div>
        ))}
      </div>
    </section>
  );
}
