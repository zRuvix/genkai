import { RiArrowGoBackFill, RiDropFill, RiSettings3Fill, RiSquareFill } from "@remixicon/react";
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { useEffect, useRef, useState } from "react";
import { DEFAULT_SETTINGS, type Settings as SettingsT } from "../store";
import { CLOSE, OPEN, SOFT } from "./motion";
import { Segmented } from "./Segmented";

/** An on/off switch: a real button with role="switch", the knob springs across. */
function Switch({ checked, onChange, label, disabled }: { checked: boolean; onChange: (v: boolean) => void; label: string; disabled?: boolean }) {
  const reduce = useReducedMotion();
  return (
    <button role="switch" aria-checked={checked} aria-label={label} className="switch" data-on={checked} disabled={disabled} onClick={() => onChange(!checked)}>
      <motion.span className="knob" layout transition={reduce ? { duration: 0 } : SOFT} />
    </button>
  );
}

/** A range slider: the real <input type="range"> sits on top, transparent, so keys and touch work. */
function Slider({ value, onChange, label, disabled }: { value: number; onChange: (v: number) => void; label: string; disabled?: boolean }) {
  return (
    <div className="slider" data-disabled={disabled || undefined}>
      <span className="slider-track"><span className="slider-fill" style={{ width: `${value}%` }} /></span>
      <span className="slider-thumb" style={{ left: `${value}%` }} />
      <input type="range" min={0} max={100} step={1} value={value} aria-label={label} disabled={disabled} onChange={(e) => onChange(Number(e.target.value))} />
    </div>
  );
}

export function SettingsButton({ settings, onChange }: { settings: SettingsT; onChange: (patch: Partial<SettingsT>) => void }) {
  const reduce = useReducedMotion();
  const [open, setOpen] = useState(false);
  const wrap = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const glass = settings.theme === "glass";

  useEffect(() => {
    if (!open) return;
    const onDown = (e: PointerEvent) => { if (!wrap.current?.contains(e.target as Node)) setOpen(false); };
    const onKey = (e: KeyboardEvent) => { if (e.key === "Escape") { setOpen(false); button.current?.focus(); } };
    window.addEventListener("pointerdown", onDown);
    window.addEventListener("keydown", onKey);
    return () => { window.removeEventListener("pointerdown", onDown); window.removeEventListener("keydown", onKey); };
  }, [open]);

  return (
    <div className="settings" ref={wrap}>
      <button ref={button} className="icon-btn" aria-label="Settings" title="Settings" aria-expanded={open} aria-haspopup="dialog" onClick={() => setOpen((o) => !o)}>
        <motion.span style={{ display: "grid" }} animate={{ rotate: open ? 90 : 0 }} transition={reduce ? { duration: 0 } : SOFT}>
          <RiSettings3Fill size={18} />
        </motion.span>
      </button>
      <AnimatePresence>
        {open && (
          <motion.div
            className="settings-panel"
            role="dialog"
            aria-label="Settings"
            initial={reduce ? false : { clipPath: "inset(0% 0% 100% 88% round 20px)", opacity: 0.6 }}
            animate={{ clipPath: "inset(0% 0% 0% 0% round 18px)", opacity: 1 }}
            exit={reduce ? { opacity: 0, transition: { duration: 0 } } : { clipPath: "inset(0% 0% 100% 88% round 20px)", opacity: 0, transition: CLOSE }}
            transition={reduce ? { duration: 0 } : OPEN}
          >
            <div className="set-head">Appearance</div>

            <div className="set-row">
              <div className="set-text"><b>Theme</b></div>
              <Segmented
                id="theme"
                label="Theme"
                value={settings.theme}
                onChange={(theme) => onChange({ theme })}
                options={[
                  { value: "glass", label: "Glass", icon: <RiDropFill size={14} /> },
                  { value: "solid", label: "Solid", icon: <RiSquareFill size={12} /> },
                ]}
              />
            </div>

            <div className="set-row col" data-disabled={!glass || undefined}>
              <div className="set-text">
                <b>Tint</b>
                <span className="num set-value">{settings.opacity}%</span>
              </div>
              <Slider label="Tint" value={settings.opacity} disabled={!glass} onChange={(opacity) => onChange({ opacity })} />
            </div>

            <div className="set-row" data-disabled={!glass || undefined}>
              <div className="set-text"><b>Grain</b></div>
              <Switch label="Grain" checked={settings.grain} disabled={!glass} onChange={(grain) => onChange({ grain })} />
            </div>

            <button className="set-reset" onClick={() => onChange(DEFAULT_SETTINGS)}>
              <RiArrowGoBackFill size={15} /> Reset to defaults
            </button>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}
