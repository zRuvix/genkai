import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { Slot } from "../data";
import { EASE } from "./motion";

export interface Series { key: string; label: string; color: string; values: number[] }

// Monotone cubic interpolation: smooth, but never dips below zero between points.
function smoothPath(pts: [number, number][]) {
  const n = pts.length;
  if (n === 0) return "";
  if (n === 1) return `M${pts[0][0]},${pts[0][1]}`;
  const dx: number[] = [], m: number[] = [], t: number[] = [];
  for (let i = 0; i < n - 1; i++) { dx[i] = pts[i + 1][0] - pts[i][0]; m[i] = (pts[i + 1][1] - pts[i][1]) / dx[i]; }
  t[0] = m[0]; t[n - 1] = m[n - 2];
  for (let i = 1; i < n - 1; i++) {
    t[i] = m[i - 1] * m[i] <= 0 ? 0 : (3 * (dx[i - 1] + dx[i])) / ((2 * dx[i] + dx[i - 1]) / m[i - 1] + (dx[i] + 2 * dx[i - 1]) / m[i]);
  }
  let d = `M${pts[0][0]},${pts[0][1]}`;
  for (let i = 0; i < n - 1; i++) {
    const h = dx[i] / 3;
    d += ` C${pts[i][0] + h},${pts[i][1] + t[i] * h} ${pts[i + 1][0] - h},${pts[i + 1][1] - t[i + 1] * h} ${pts[i + 1][0]},${pts[i + 1][1]}`;
  }
  return d;
}

function niceMax(v: number) {
  if (v <= 0) return 1;
  const exp = 10 ** Math.floor(Math.log10(v));
  for (const step of [1, 1.5, 2, 2.5, 3, 4, 5, 6, 8, 10]) if (step * exp >= v) return step * exp;
  return 10 * exp;
}

export function AreaChart(props: { series: Series[]; slots: Slot[]; format: (v: number) => string; axisFormat: (v: number) => string; drawKey: string }) {
  const reduce = useReducedMotion();
  const ref = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(720);
  const [H, setH] = useState(270);
  const [hover, setHover] = useState<number | null>(null);

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const ro = new ResizeObserver(([e]) => {
      setWidth(Math.max(240, e.contentRect.width));
      setH(Math.max(180, e.contentRect.height));
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  useEffect(() => setHover(null), [props.drawKey]);

  const n = props.slots.length;
  const pad = { l: 58, r: 6, t: 10, b: 28 };
  const iw = width - pad.l - pad.r, ih = H - pad.t - pad.b;
  const live = props.series.filter((s) => s.values.some((v) => v > 0));
  const max = niceMax(Math.max(0, ...live.flatMap((s) => s.values)) * 1.08);
  const x = (i: number) => pad.l + (n <= 1 ? iw / 2 : (i / (n - 1)) * iw);
  const y = (v: number) => pad.t + ih - (v / max) * ih;
  const ordered = [...live].sort((a, b) => b.values.reduce((s, v) => s + v, 0) - a.values.reduce((s, v) => s + v, 0));
  const labels = n <= 1 ? [0] : [0, Math.round((n - 1) / 3), Math.round(((n - 1) * 2) / 3), n - 1];

  function onMove(e: React.PointerEvent<SVGRectElement>) {
    const box = e.currentTarget.ownerSVGElement!.getBoundingClientRect();
    const px = e.clientX - box.left;
    setHover(Math.max(0, Math.min(n - 1, Math.round(((px - pad.l) / iw) * (n - 1)))));
  }

  const rows = hover === null ? [] : props.series.map((s) => ({ s, v: s.values[hover] })).filter((r) => r.v > 0).sort((a, b) => b.v - a.v);
  const sum = rows.reduce((a, r) => a + r.v, 0);
  const tipLeft = hover === null ? 0 : x(hover) > width - 220 ? x(hover) - 204 : x(hover) + 14;

  return (
    <div className="chart" ref={ref}>
      <svg viewBox={`0 0 ${width} ${H}`}>
        <defs>
          {live.map((s) => (
            <linearGradient key={s.key} id={`fill-${s.key}`} x1="0" y1="0" x2="0" y2="1">
              <stop offset="0" stopColor={s.color} stopOpacity=".2" />
              <stop offset="1" stopColor={s.color} stopOpacity="0" />
            </linearGradient>
          ))}
        </defs>
        {[0, 1 / 3, 2 / 3, 1].map((f) => (
          <g key={f}>
            <line className="gridline" x1={pad.l} x2={width - pad.r} y1={y(max * f)} y2={y(max * f)} />
            <text className="axis" x={pad.l - 12} y={y(max * f) + 4} textAnchor="end">{props.axisFormat(max * f)}</text>
          </g>
        ))}
        {labels.map((i, k) => (
          <text key={i} className="axis" x={x(i)} y={H - 6} textAnchor={k === 0 ? "start" : k === labels.length - 1 ? "end" : "middle"}>
            {props.slots[i]?.label}
          </text>
        ))}
        <AnimatePresence mode="wait">
          <motion.g key={props.drawKey} initial={{ opacity: 1 }} exit={{ opacity: 0, transition: { duration: 0.15 } }}>
            {ordered.map((s, k) => {
              const line = smoothPath(s.values.map((v, i) => [x(i), y(v)]));
              return (
                <g key={s.key}>
                  <motion.path
                    d={`${line} L${x(n - 1)},${y(0)} L${x(0)},${y(0)} Z`}
                    fill={`url(#fill-${s.key})`}
                    initial={reduce ? false : { opacity: 0 }}
                    animate={{ opacity: 1 }}
                    transition={{ duration: 0.8, ease: EASE, delay: 0.35 + k * 0.08 }}
                  />
                  <motion.path
                    d={line}
                    fill="none"
                    stroke={s.color}
                    strokeWidth={2.2}
                    strokeLinecap="round"
                    strokeLinejoin="round"
                    initial={reduce ? false : { pathLength: 0 }}
                    animate={{ pathLength: 1 }}
                    transition={{ duration: 1, ease: EASE, delay: k * 0.08 }}
                  />
                </g>
              );
            })}
          </motion.g>
        </AnimatePresence>
        {hover !== null && (
          <>
            <line x1={x(hover)} x2={x(hover)} y1={pad.t} y2={pad.t + ih} stroke="rgb(255 255 255 / .16)" strokeDasharray="3 4" />
            {rows.map((r) => <circle key={r.s.key} cx={x(hover)} cy={y(r.v)} r={4} fill={r.s.color} stroke="var(--surface)" strokeWidth={2} />)}
          </>
        )}
        <rect x={pad.l} y={0} width={Math.max(0, iw)} height={H} fill="transparent" onPointerMove={onMove} onPointerLeave={() => setHover(null)} />
      </svg>
      <AnimatePresence>
        {hover !== null && (
          <motion.div
            className="chart-tip"
            initial={{ opacity: 0, y: 6 }}
            animate={{ opacity: 1, y: 0, left: tipLeft }}
            exit={{ opacity: 0, y: 6, transition: { duration: 0.12 } }}
            transition={reduce ? { duration: 0 } : { type: "spring", stiffness: 500, damping: 40 }}
          >
            <div className="head">{props.slots[hover]?.long}</div>
            {rows.length === 0 && <div className="row"><span>No usage</span></div>}
            {rows.map((r) => (
              <div className="row" key={r.s.key}>
                <span><i className="pdot" style={{ background: r.s.color }} />{r.s.label}</span>
                <b className="num">{props.format(r.v)}</b>
              </div>
            ))}
            {rows.length > 1 && <div className="row total"><span>Total</span><span className="num">{props.format(sum)}</span></div>}
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}
