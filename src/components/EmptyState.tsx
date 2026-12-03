import type { ComponentType, ReactNode } from "react";
import { motion } from "framer-motion";
import { spring } from "../lib/motion";

export function EmptyState({
  icon: Icon,
  title,
  message,
  action,
}: {
  icon: ComponentType<{ size?: number }>;
  title: string;
  message: string;
  /** A button under the message. */
  action?: ReactNode;
}) {
  return (
    <div className="flex flex-1 flex-col items-center justify-center px-8 pb-16 text-center">
      <motion.div
        initial={{ opacity: 0, scale: 0.8, y: 8 }}
        animate={{ opacity: 1, scale: 1, y: 0 }}
        transition={{ ...spring.bouncy, delay: 0.05 }}
        className="mb-4 flex size-16 items-center justify-center rounded-[18px] bg-card text-accent shadow-(--shadow-card)"
      >
        <Icon size={28} />
      </motion.div>
      <motion.h2
        initial={{ opacity: 0, y: 6 }}
        animate={{ opacity: 1, y: 0 }}
        transition={{ ...spring.smooth, delay: 0.1 }}
        className="text-[17px] font-semibold tracking-[-0.02em]"
      >
        {title}
      </motion.h2>
      <motion.p
        initial={{ opacity: 0, y: 6 }}
        animate={{ opacity: 1, y: 0 }}
        transition={{ ...spring.smooth, delay: 0.15 }}
        className="mt-1.5 max-w-sm text-[13px] leading-relaxed text-label-2"
      >
        {message}
      </motion.p>
      {action && (
        <motion.div
          initial={{ opacity: 0, y: 6 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ ...spring.smooth, delay: 0.2 }}
          className="mt-4"
        >
          {action}
        </motion.div>
      )}
    </div>
  );
}
