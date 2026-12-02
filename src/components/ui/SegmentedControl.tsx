import { motion } from "framer-motion";
import { spring } from "../../lib/motion";

/** macOS-style segmented control. The selected pill slides between segments. */
export function SegmentedControl<T extends string>({
  id,
  label,
  value,
  options,
  onChange,
}: {
  /** Unique per control on screen; scopes the sliding pill's layout animation. */
  id: string;
  label: string;
  value: T;
  options: { value: T; label: string }[];
  onChange: (value: T) => void;
}) {
  return (
    <div role="radiogroup" aria-label={label} className="flex h-8 items-center rounded-[9px] bg-fill p-0.5">
      {options.map((o) => {
        const active = o.value === value;
        return (
          <button
            key={o.value}
            type="button"
            role="radio"
            aria-checked={active}
            onClick={() => onChange(o.value)}
            className="relative h-7 rounded-[7px] px-3 text-[12px] font-medium outline-none"
          >
            {active && (
              <motion.span
                layoutId={`segment-${id}`}
                transition={spring.snappy}
                className="absolute inset-0 rounded-[7px] bg-card shadow-[0_1px_3px_rgb(0_0_0/0.12),0_0_0_0.5px_rgb(0_0_0/0.05)] dark:bg-[#5b5b60]"
              />
            )}
            <span className={`relative ${active ? "text-label" : "text-label-2"}`}>{o.label}</span>
          </button>
        );
      })}
    </div>
  );
}
