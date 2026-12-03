import type { Transition, Variants } from "framer-motion";

/** Spring presets. Every animation in Wipe uses one of these: no linear or eased tweens. */
export const spring = {
  /** Buttons, toggles, press feedback. */
  snappy: { type: "spring", stiffness: 520, damping: 34, mass: 0.8 },
  /** Panels, pages, list items. */
  smooth: { type: "spring", stiffness: 320, damping: 32 },
  /** Large surfaces: sheets and modals. */
  gentle: { type: "spring", stiffness: 210, damping: 26 },
  /** Small playful accents, such as a checkmark landing. */
  bouncy: { type: "spring", stiffness: 420, damping: 18 },
} satisfies Record<string, Transition>;

/** Page transition: slide in from the right, fade out to the left. */
export const pageVariants: Variants = {
  initial: { opacity: 0, x: 28 },
  animate: { opacity: 1, x: 0, transition: spring.smooth },
  exit: { opacity: 0, x: -18, transition: spring.snappy },
};

/**
 * Shared-element id for the uninstall sheet: the Uninstall button morphs into the
 * progress ring, then the scan radar, then the final checkmark.
 */
export const UNINSTALL_ACTION = "uninstall-action";

/** Spring press feedback for anything clickable. */
export const pressable = {
  whileHover: { y: -1 },
  whileTap: { scale: 0.96 },
  transition: spring.snappy,
} as const;
