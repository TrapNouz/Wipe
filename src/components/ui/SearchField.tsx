import type { Ref } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { spring } from "../../lib/motion";
import { SearchIcon, XIcon } from "../icons";

export function SearchField({
  value,
  onChange,
  placeholder = "Search",
  inputRef,
}: {
  value: string;
  onChange: (value: string) => void;
  placeholder?: string;
  inputRef?: Ref<HTMLInputElement>;
}) {
  return (
    <div className="relative flex h-8 w-60 items-center">
      <SearchIcon size={14} className="pointer-events-none absolute left-2.5 text-label-3" />
      <input
        ref={inputRef}
        type="search"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => e.key === "Escape" && onChange("")}
        placeholder={placeholder}
        spellCheck={false}
        aria-label={placeholder}
        className="h-full w-full rounded-[9px] bg-fill pl-8 pr-8 text-[13px] outline-none transition-shadow duration-200 placeholder:text-label-3 focus:shadow-[0_0_0_3px_color-mix(in_srgb,var(--accent)_35%,transparent)] focus-visible:outline-none [&::-webkit-search-cancel-button]:hidden"
      />
      <AnimatePresence>
        {value && (
          <motion.button
            type="button"
            aria-label="Clear search"
            onClick={() => onChange("")}
            initial={{ opacity: 0, scale: 0.5 }}
            animate={{ opacity: 1, scale: 1 }}
            exit={{ opacity: 0, scale: 0.5 }}
            whileTap={{ scale: 0.85 }}
            transition={spring.snappy}
            className="absolute right-2 flex size-4 items-center justify-center rounded-full bg-label-3 text-white"
          >
            <XIcon size={9} strokeWidth={3} />
          </motion.button>
        )}
      </AnimatePresence>
    </div>
  );
}
