import type { ReactNode } from "react";
import { motion } from "framer-motion";
import { spring } from "../../lib/motion";

/** Toggleable filter chip. The filled state fades in (opacity only). */
export function Chip({ active, onClick, children }: { active: boolean; onClick: () => void; children: ReactNode }) {
  return (
    <motion.button
      type="button"
      aria-pressed={active}
      onClick={onClick}
      whileTap={{ scale: 0.94 }}
      transition={spring.snappy}
      className="relative h-7 rounded-full px-3 text-[12px] font-medium outline-none"
    >
      <span className="absolute inset-0 rounded-full border border-separator" />
      <motion.span
        initial={false}
        animate={{ opacity: active ? 1 : 0, scale: active ? 1 : 0.85 }}
        transition={spring.snappy}
        className="absolute inset-0 rounded-full bg-accent"
      />
      <span className={`relative transition-colors duration-150 ${active ? "text-accent-fg" : "text-label-2"}`}>
        {children}
      </span>
    </motion.button>
  );
}
