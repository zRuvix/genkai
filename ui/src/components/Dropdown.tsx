import { RiArrowDownSFill, RiCheckFill } from "@remixicon/react";
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { CLOSE, GLIDE, OPEN } from "./motion";

export interface DropdownOption { value: string; label: string; swatch?: string; meta?: ReactNode }

/**
 * The trigger is the panel: opening grows the pill into the menu with a clip-path,
 * so there is never a second box popping up under it.
 */
export function Dropdown(props: { label: string; value: string; options: DropdownOption[]; onChange: (v: string) => void }) {
  const reduce = useReducedMotion();
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(0);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const panelRef = useRef<HTMLDivElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ tw: 160, th: 40, pw: 248, ph: 200 });
  const current = props.options.find((o) => o.value === props.value) ?? props.options[0];

  useLayoutEffect(() => {
    if (!open) return;
    const t = triggerRef.current, p = panelRef.current;
    if (t && p) setSize({ tw: t.offsetWidth, th: t.offsetHeight, pw: p.offsetWidth, ph: p.offsetHeight });
    setActive(Math.max(0, props.options.findIndex((o) => o.value === props.value)));
    listRef.current?.focus();
  }, [open]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    if (!open) return;
    const onDown = (e: PointerEvent) => {
      if (!panelRef.current?.contains(e.target as Node)) close();
    };
    window.addEventListener("pointerdown", onDown);
    return () => window.removeEventListener("pointerdown", onDown);
  }, [open]);

  function close() {
    (document.activeElement as HTMLElement | null)?.blur();
    setOpen(false);
    // The trigger is hidden while open; focus it once it is visible again.
    requestAnimationFrame(() => triggerRef.current?.focus());
  }
  function choose(i: number) {
    props.onChange(props.options[i].value);
    close();
  }
  function onKey(e: React.KeyboardEvent) {
    const n = props.options.length;
    if (e.key === "ArrowDown") { e.preventDefault(); setActive((a) => (a + 1) % n); }
    else if (e.key === "ArrowUp") { e.preventDefault(); setActive((a) => (a - 1 + n) % n); }
    else if (e.key === "Home") { e.preventDefault(); setActive(0); }
    else if (e.key === "End") { e.preventDefault(); setActive(n - 1); }
    else if (e.key === "Enter" || e.key === " ") { e.preventDefault(); choose(active); }
    else if (e.key === "Escape" || e.key === "Tab") { e.preventDefault(); close(); }
  }

  const closedClip = `inset(0px ${size.pw - size.tw}px ${size.ph - size.th}px 0px round 20px)`;
  const openClip = "inset(0px 0px 0px 0px round 16px)";

  return (
    <div className="dd">
      <button
        ref={triggerRef}
        className="dd-trigger"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-label={`${props.label}: ${current.label}`}
        onClick={() => setOpen(true)}
        onKeyDown={(e) => { if (e.key === "ArrowDown") { e.preventDefault(); setOpen(true); } }}
        style={{ visibility: open ? "hidden" : "visible" }}
      >
        {current.swatch && <span className="pdot" style={{ background: current.swatch }} />}
        {current.label}
        <RiArrowDownSFill size={18} />
      </button>

      <AnimatePresence>
        {open && (
          <motion.div
            ref={panelRef}
            className="dd-panel"
            initial={reduce ? false : { clipPath: closedClip }}
            animate={{ clipPath: openClip }}
            exit={reduce ? { opacity: 0, transition: { duration: 0 } } : { clipPath: closedClip, transition: CLOSE }}
            transition={reduce ? { duration: 0 } : OPEN}
          >
            <button className="dd-head" onClick={close} aria-label="Close" style={{ width: "100%" }}>
              <span>{props.label}</span>
              <RiArrowDownSFill size={18} style={{ marginLeft: "auto", rotate: "180deg" }} />
            </button>
            <div
              ref={listRef}
              className="dd-list"
              role="listbox"
              tabIndex={-1}
              aria-label={props.label}
              aria-activedescendant={`dd-opt-${active}`}
              onKeyDown={onKey}
            >
              {props.options.map((o, i) => (
                <motion.button
                  key={o.value}
                  id={`dd-opt-${i}`}
                  role="option"
                  tabIndex={-1}
                  aria-selected={o.value === props.value}
                  data-active={i === active}
                  className="dd-item"
                  onPointerEnter={() => setActive(i)}
                  onClick={() => choose(i)}
                  initial={reduce ? false : { opacity: 0, y: 8, filter: "blur(4px)" }}
                  animate={{ opacity: 1, y: 0, filter: "blur(0px)" }}
                  transition={reduce ? { duration: 0 } : { duration: 0.45, ease: [0.22, 1, 0.36, 1], delay: 0.06 + i * 0.04 }}
                >
                  {i === active && <motion.span layoutId="dd-highlight" className="dd-glow" style={{ inset: 0 }} transition={reduce ? { duration: 0 } : GLIDE} />}
                  {o.swatch ? <span className="pdot" style={{ background: o.swatch }} /> : <span className="pdot" style={{ background: "var(--surface-3)" }} />}
                  <span>{o.label}</span>
                  {o.meta && <span style={{ marginLeft: "auto", color: "var(--faint)", fontSize: 12.5 }}>{o.meta}</span>}
                  {o.value === props.value && <RiCheckFill size={16} className="check" style={o.meta ? { marginLeft: 8 } : undefined} />}
                </motion.button>
              ))}
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}
