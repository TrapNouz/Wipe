import type { ReactNode } from "react";
import { motion } from "framer-motion";
import { spring } from "../../lib/motion";

type Variant = "primary" | "destructive" | "secondary" | "plain";

const styles: Record<Variant, string> = {
  primary: "bg-accent text-accent-fg shadow-[0_1px_2px_rgb(0_0_0/0.12)]",
  destructive: "bg-danger text-white shadow-[0_1px_2px_rgb(0_0_0/0.12)]",
  secondary: "bg-fill text-label hover:bg-fill-2",
  plain: "text-accent hover:bg-fill",
};

/** Rounded push button with spring press feedback. */
export function Button({
  variant = "secondary",
  onClick,
  disabled,
  autoFocus,
  wide,
  layoutId,
  type = "button",
  children,
}: {
  variant?: Variant;
  /** "submit" sends the form it is in (Enter does too). */
  type?: "button" | "submit";
  onClick?: () => void;
  disabled?: boolean;
  autoFocus?: boolean;
  /** Fill the available width. */
  wide?: boolean;
  /** Shared-element id, so the button can morph into another element. */
  layoutId?: string;
  children: ReactNode;
}) {
  return (
    <motion.button
      type={type}
      onClick={onClick}
      disabled={disabled}
      autoFocus={autoFocus}
      layoutId={layoutId}
      // Set inline so a morph animates the corners instead of stretching them.
      style={layoutId ? { borderRadius: 10 } : undefined}
      whileHover={disabled ? undefined : { y: -1 }}
      whileTap={disabled ? undefined : { scale: 0.96 }}
      transition={spring.snappy}
      className={`flex h-9 items-center justify-center gap-1.5 rounded-[10px] px-4 text-[13px] font-semibold transition-colors duration-150 disabled:opacity-45 ${styles[variant]} ${wide ? "flex-1" : ""}`}
    >
      {children}
    </motion.button>
  );
}
