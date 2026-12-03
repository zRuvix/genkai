import { motion, useReducedMotion, useSpring, useTransform } from "motion/react";
import { useEffect } from "react";
import { FILL } from "./motion";

/** A number that springs to its new value instead of jumping. */
export function AnimatedNumber({ value, format, className }: { value: number; format: (v: number) => string; className?: string }) {
  const reduce = useReducedMotion();
  const spring = useSpring(reduce ? value : 0, FILL);
  const text = useTransform(spring, (v) => format(Math.max(0, v)));
  useEffect(() => {
    if (reduce) spring.jump(value);
    else spring.set(value);
  }, [value, reduce, spring]);
  return <motion.span className={className}>{text}</motion.span>;
}
