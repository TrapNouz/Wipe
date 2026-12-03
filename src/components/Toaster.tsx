import { useEffect, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { spring } from "../lib/motion";
import { TOAST_MS, useToasts, type Toast } from "../lib/toast";
import { AlertIcon, CheckIcon } from "./icons";

/** The toast stack, bottom right. Newest at the bottom; the others move up. */
export function Toaster() {
  const toasts = useToasts((s) => s.toasts);
  return (
    <div
      aria-live="polite"
      className="pointer-events-none fixed right-5 bottom-5 z-[60] flex w-[320px] flex-col items-stretch gap-2"
    >
      <AnimatePresence initial={false}>
        {toasts.map((t) => (
          <ToastCard key={t.id} toast={t} />
        ))}
      </AnimatePresence>
    </div>
  );
}

function ToastCard({ toast }: { toast: Toast }) {
  const dismiss = useToasts((s) => s.dismiss);
  const [hovered, setHovered] = useState(false);
  useEffect(() => {
    if (hovered) return;
    const timer = setTimeout(() => dismiss(toast.id), TOAST_MS);
    return () => clearTimeout(timer);
  }, [hovered, toast.id, dismiss]);

  return (
    <motion.button
      type="button"
      layout
      initial={{ opacity: 0, x: 48, scale: 0.96 }}
      animate={{ opacity: 1, x: 0, scale: 1 }}
      exit={{ opacity: 0, x: 48, scale: 0.96, transition: spring.snappy }}
      transition={spring.smooth}
      onClick={() => dismiss(toast.id)}
      onHoverStart={() => setHovered(true)}
      onHoverEnd={() => setHovered(false)}
      title="Dismiss"
      className="pointer-events-auto flex items-start gap-3 rounded-[14px] border border-separator bg-card/90 px-3.5 py-3 text-left shadow-(--shadow-raised) backdrop-blur-xl"
    >
      <span
        className={`mt-px flex size-5 shrink-0 items-center justify-center rounded-full ${
          toast.tone === "success" ? "bg-success text-white" : toast.tone === "error" ? "bg-danger text-white" : "bg-fill-2 text-label-2"
        }`}
      >
        {toast.tone === "success" ? <CheckIcon size={12} strokeWidth={3} /> : <AlertIcon size={12} />}
      </span>
      <span className="min-w-0">
        <span className="block text-[12.5px] font-semibold">{toast.title}</span>
        {toast.detail && <span className="mt-0.5 block text-[12px] leading-snug text-label-2">{toast.detail}</span>}
      </span>
    </motion.button>
  );
}
