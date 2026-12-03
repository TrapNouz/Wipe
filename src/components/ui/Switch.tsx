import { motion } from "framer-motion";
import { spring } from "../../lib/motion";

/** iOS-style switch. The knob slides on a spring; the green track fades in. */
export function Switch({
  checked,
  onChange,
  label,
  ariaLabel,
}: {
  checked: boolean;
  onChange: (checked: boolean) => void;
  /** Visible text next to the switch; may be empty when the row shows its own label. */
  label: string;
  ariaLabel?: string;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={ariaLabel ?? label}
      onClick={() => onChange(!checked)}
      className="flex items-center gap-2 text-[12px] text-label-2 outline-none"
    >
      <span className="relative h-[22px] w-[38px] shrink-0 rounded-full bg-fill-2">
        <motion.span
          initial={false}
          animate={{ opacity: checked ? 1 : 0 }}
          transition={spring.snappy}
          className="absolute inset-0 rounded-full bg-success"
        />
        <motion.span
          initial={false}
          animate={{ x: checked ? 16 : 0 }}
          whileTap={{ scaleX: 1.15 }}
          transition={spring.snappy}
          className="absolute left-[2px] top-[2px] size-[18px] rounded-full bg-white shadow-[0_2px_4px_rgb(0_0_0/0.2),0_0_0_0.5px_rgb(0_0_0/0.04)]"
        />
      </span>
      {label}
    </button>
  );
}
