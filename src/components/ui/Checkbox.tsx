import { motion } from "framer-motion";
import { spring } from "../../lib/motion";
import { CheckIcon } from "../icons";

/** Rounded checkbox: the fill and the check spring in. */
export function Checkbox({
  checked,
  onChange,
  ariaLabel,
  disabled,
}: {
  checked: boolean;
  onChange: (checked: boolean) => void;
  ariaLabel: string;
  disabled?: boolean;
}) {
  return (
    <motion.button
      type="button"
      role="checkbox"
      aria-checked={checked}
      aria-label={ariaLabel}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      whileTap={disabled ? undefined : { scale: 0.86 }}
      transition={spring.snappy}
      className="relative flex size-[18px] shrink-0 items-center justify-center rounded-[5px] border-[1.5px] border-label-3/60 disabled:opacity-35"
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
