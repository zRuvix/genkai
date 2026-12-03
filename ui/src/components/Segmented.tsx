import { motion, useReducedMotion } from "motion/react";
import type { ReactNode } from "react";
import { GLIDE } from "./motion";

export interface SegOption<T extends string> { value: T; label: string; icon?: ReactNode }

/** Pill group whose active marker glides between options. */
export function Segmented<T extends string>(props: {
  id: string;
  label: string;
  options: SegOption<T>[];
  value: T;
  onChange: (v: T) => void;
  disabled?: boolean;
}) {
  const reduce = useReducedMotion();
  return (
    <div className="seg" role="group" aria-label={props.label}>
      {props.options.map((o) => {
        const on = o.value === props.value;
        return (
          <button
            key={o.value}
            className="seg-btn"
            aria-pressed={on}
            disabled={props.disabled}
            onClick={() => props.onChange(o.value)}
          >
            {on && (
              <motion.span
                layoutId={`seg-${props.id}`}
                className="seg-pill"
                transition={reduce ? { duration: 0 } : GLIDE}
              />
            )}
            {o.icon}
            <span>{o.label}</span>
          </button>
        );
      })}
    </div>
  );
}
