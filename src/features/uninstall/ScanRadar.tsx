import type { ReactNode } from "react";
import { AnimatePresence, motion } from "framer-motion";
import type { InstalledApp, ScanProgress } from "../../lib/ipc";
import { spring, UNINSTALL_ACTION } from "../../lib/motion";
import { CountUp } from "../../components/ui/CountUp";
import { AppIcon } from "../apps/AppIcon";

const PULSES = [0, 1.2];

/** The backend names each area; folders (Program Files, AppData\Local…) are shown as is. */
const AREAS: Record<string, string> = {
  "Install folder": "Checking the install folder",
  "App data": "Checking the app's data folder",
  Registry: "Searching the registry",
  "Installed apps": "Checking Installed apps",
  Shortcuts: "Checking shortcuts",
  "Safety check": "Making sure each item is safe to remove",
};

const describe = (area: string) => `${AREAS[area] ?? `Searching ${area}`}…`;

/**
 * The leftover scan: a radar sweeping around the app's icon, the place being searched,
 * and live counters. With reduced motion the sweep and pulses stand still.
 */
export function ScanRadar({
  app,
  icon,
  title,
  subtitle,
  progress,
}: {
  app?: InstalledApp;
  /** Shown instead of the app's icon (History has no InstalledApp). */
  icon?: ReactNode;
  title: string;
  /** Replaces the area line, e.g. which app of several is being scanned. */
  subtitle?: string;
  progress: ScanProgress | null;
}) {
  return (
    <div className="flex flex-col items-center text-center">
      <motion.div
        layoutId={UNINSTALL_ACTION}
        transition={spring.smooth}
        style={{ borderRadius: 999 }}
        className="relative flex size-[128px] items-center justify-center overflow-hidden bg-accent/[0.07]"
      >
        {PULSES.map((delay) => (
          <motion.span
            key={delay}
            aria-hidden
            className="absolute inset-0 rounded-full border border-accent/40"
            initial={{ scale: 0.35, opacity: 0 }}
            animate={{ scale: 1, opacity: [0, 0.8, 0] }}
            transition={{ repeat: Infinity, duration: 2.4, delay, ease: "easeOut" }}
          />
        ))}
        <motion.span
          aria-hidden
          className="absolute inset-0 rounded-full"
          style={{
            background:
              "conic-gradient(from 0deg, transparent 0deg, transparent 280deg, color-mix(in srgb, var(--accent) 38%, transparent) 360deg)",
          }}
          animate={{ rotate: 360 }}
          transition={{ repeat: Infinity, duration: 2.2, ease: "linear" }}
        />
        <span aria-hidden className="absolute inset-[22%] rounded-full border border-accent/15" />
        <span className="relative">
          {icon ?? (app && <AppIcon app={app} size={44} />)}
        </span>
      </motion.div>

      <h2 className="mt-5 text-[17px] font-bold tracking-[-0.02em]">{title}</h2>
      {subtitle && <p className="mt-0.5 text-[12px] text-label-3">{subtitle}</p>}
      <div className="relative mt-1 h-5 w-full overflow-hidden text-[13px] text-label-2">
        <AnimatePresence mode="popLayout" initial={false}>
          <motion.p
            key={progress?.area ?? "start"}
            initial={{ opacity: 0, y: 10 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -10 }}
            transition={spring.snappy}
          >
            {progress ? describe(progress.area) : "Looking for leftovers…"}
          </motion.p>
        </AnimatePresence>
      </div>

      <div className="mt-5 grid w-full grid-cols-2 gap-2.5">
        <Counter value={progress?.checked ?? 0} label="places checked" />
        <Counter value={progress?.found ?? 0} label="possible leftovers" />
      </div>
    </div>
  );
}

function Counter({ value, label }: { value: number; label: string }) {
  return (
    <div className="rounded-[12px] bg-fill px-3 py-2.5">
      <CountUp value={value} className="block text-[20px] font-bold tracking-[-0.02em]" />
      <span className="text-[11.5px] text-label-2">{label}</span>
    </div>
  );
}
