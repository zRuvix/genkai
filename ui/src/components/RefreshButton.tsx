import { RiCheckFill, RiLoopRightFill } from "@remixicon/react";
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { useEffect, useRef, useState } from "react";

type Phase = "idle" | "working" | "done";

/** idle → working → done → idle; the status lives in the button itself. */
export function RefreshButton({ loading, loads, onRefresh, hidden }: { loading: boolean; loads: number; onRefresh: () => void; hidden?: boolean }) {
  const reduce = useReducedMotion();
  const [phase, setPhase] = useState<Phase>("idle");
  const started = useRef(0);
  const seenLoads = useRef(loads);

  useEffect(() => {
    if (loading) return;
    if (phase !== "working" || loads === seenLoads.current) return;
    seenLoads.current = loads;
    // Keep the spinner up long enough that success never flashes.
    const wait = Math.max(0, 900 - (Date.now() - started.current));
    const t1 = setTimeout(() => setPhase("done"), wait);
    const t2 = setTimeout(() => setPhase("idle"), wait + 1400);
    return () => { clearTimeout(t1); clearTimeout(t2); };
  }, [loading, loads, phase]);

  if (hidden) return null;
  const label = phase === "working" ? "Refreshing" : phase === "done" ? "Up to date" : "Refresh (R)";
  return (
    <button
      className="icon-btn"
      data-phase={phase}
      aria-label={label}
      title={label}
      disabled={phase === "working"}
      style={phase === "working" ? { opacity: 1, cursor: "progress" } : undefined}
      onClick={() => { started.current = Date.now(); seenLoads.current = loads; setPhase("working"); onRefresh(); }}
    >
      <span role="status" aria-live="polite" style={{ position: "absolute", width: 1, height: 1, overflow: "hidden", clipPath: "inset(50%)" }}>{phase === "idle" ? "" : label}</span>
      <AnimatePresence mode="popLayout" initial={false}>
        {phase === "done" ? (
          <motion.span key="done" initial={{ scale: 0.5, opacity: 0 }} animate={{ scale: 1, opacity: 1 }} exit={{ scale: 0.5, opacity: 0 }} transition={{ type: "spring", stiffness: 420, damping: 18 }}>
            <RiCheckFill size={18} />
          </motion.span>
        ) : (
          <motion.span
            key="spin"
            initial={{ scale: 0.5, opacity: 0 }}
            animate={{ scale: 1, opacity: 1, rotate: phase === "working" && !reduce ? 360 : 0 }}
            exit={{ scale: 0.5, opacity: 0 }}
            transition={phase === "working" ? { rotate: { repeat: Infinity, duration: 0.9, ease: "linear" } } : { duration: 0.25 }}
            style={{ display: "grid" }}
          >
            <RiLoopRightFill size={18} />
          </motion.span>
        )}
      </AnimatePresence>
    </button>
  );
}
