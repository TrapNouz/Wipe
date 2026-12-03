import { motion } from "framer-motion";
import { spring } from "../../lib/motion";

/**
 * Circular progress. `progress` from 0 to 1 springs the arc forward; `null` spins a
 * short arc for work whose length isn't known.
 */
export function ProgressRing({
  progress,
  size = 44,
  stroke = 3.5,
  className = "text-accent",
}: {
  progress: number | null;
  size?: number;
  stroke?: number;
  className?: string;
}) {
  const r = (size - stroke) / 2;
  const indeterminate = progress === null;
  return (
    <motion.svg
      width={size}
      height={size}
      viewBox={`0 0 ${size} ${size}`}
      className={className}
      role="progressbar"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={indeterminate ? undefined : Math.round(progress * 100)}
      // Start at 12 o'clock; spin forever while indeterminate.
      initial={{ rotate: -90 }}
      animate={{ rotate: indeterminate ? 270 : -90 }}
      transition={indeterminate ? { repeat: Infinity, ease: "linear", duration: 1 } : spring.smooth}
    >
      <circle cx={size / 2} cy={size / 2} r={r} fill="none" stroke="currentColor" strokeOpacity={0.16} strokeWidth={stroke} />
      <motion.circle
        cx={size / 2}
        cy={size / 2}
        r={r}
        fill="none"
        stroke="currentColor"
        strokeWidth={stroke}
        strokeLinecap="round"
        initial={{ pathLength: indeterminate ? 0.28 : 0 }}
        animate={{ pathLength: indeterminate ? 0.28 : Math.max(0.02, Math.min(1, progress)) }}
        transition={spring.smooth}
      />
    </motion.svg>
  );
}
