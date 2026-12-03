import { motion } from "framer-motion";
import { spring } from "../../lib/motion";
import { CheckIcon } from "../icons";

/** Rounded checkbox: the fill and the check spring in. */
export function Checkbox({
  checked,
  onChange,
  ariaLabel,
}: {
  checked: boolean;
  onChange: (checked: boolean) => void;
  ariaLabel: string;
}) {
  return (
    <motion.button
      type="button"
      role="checkbox"
      aria-checked={checked}
      aria-label={ariaLabel}
      onClick={() => onChange(!checked)}
      whileTap={{ scale: 0.86 }}
      transition={spring.snappy}
      className="relative flex size-[18px] shrink-0 items-center justify-center rounded-[5px] border-[1.5px] border-label-3/60"
    >
      <motion.span
        initial={false}
        animate={{ opacity: checked ? 1 : 0, scale: checked ? 1 : 0.6 }}
        transition={spring.snappy}
        className="absolute -inset-[1.5px] rounded-[5px] bg-accent"
      />
      <motion.span
        initial={false}
        animate={{ opacity: checked ? 1 : 0, scale: checked ? 1 : 0.3 }}
        transition={spring.bouncy}
        className="relative text-accent-fg"
      >
        <CheckIcon size={12} strokeWidth={3} />
      </motion.span>
    </motion.button>
  );
}
