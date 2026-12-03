import { useEffect, useRef } from "react";
import { animate, motion, useMotionValue, useReducedMotion, useTransform } from "framer-motion";

/**
 * A number that springs to its value: from 0 on first show, then from wherever it is.
 * The spring is critically damped, so it never overshoots (a size never reads larger
 * than it is). Updates the text without re-rendering React.
 */
export function CountUp({
  value,
  format = (n) => Math.round(n).toLocaleString(),
  className,
}: {
  value: number;
  format?: (n: number) => string;
  className?: string;
}) {
  const reduce = useReducedMotion();
  const current = useMotionValue(reduce ? value : 0);
  const formatRef = useRef(format);
  useEffect(() => {
    formatRef.current = format;
  });
  const text = useTransform(current, (n) => formatRef.current(n));

  useEffect(() => {
    if (reduce) {
      current.set(value);
      return;
    }
    const controls = animate(current, value, { type: "spring", stiffness: 110, damping: 21, restDelta: 0.5 });
    return () => controls.stop();
  }, [value, reduce, current]);

  return <motion.span className={`tabular-nums ${className ?? ""}`}>{text}</motion.span>;
}
