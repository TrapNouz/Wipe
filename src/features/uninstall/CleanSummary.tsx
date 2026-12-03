import { useState, type ReactNode } from "react";
import { AnimatePresence, motion } from "framer-motion";
import type { CleanReport } from "../../lib/ipc";
import { formatBytes, pluralize } from "../../lib/format";
import { spring, UNINSTALL_ACTION } from "../../lib/motion";
import { Button } from "../../components/ui/Button";
import { CountUp } from "../../components/ui/CountUp";
import { AlertIcon, CheckIcon, ChevronIcon } from "../../components/icons";

/** After cleaning: space freed, what was removed, and what was not (with reasons). */
export function CleanSummary({
  report,
  backupNote,
  footer,
  onHistory,
  onDone,
}: {
  report: CleanReport;
  /** What happens to the backup; shown under the counts. */
  backupNote: string | null;
  /** Replaces the Open History / Done buttons (the "Keep the backup?" choice). */
  footer?: ReactNode;
  /** Hidden when History is turned off. */
  onHistory?: () => void;
  onDone: () => void;
}) {
  const [open, setOpen] = useState(false);
  const { session, removed, alreadyGone, freedBytes, notRemoved } = report;
  const dry = session.dryRun;
  const ok = removed + alreadyGone > 0 || notRemoved.length === 0;

  const title = dry
    ? "Dry run finished"
    : ok
      ? `${session.appName} is cleaned up`
      : "Nothing could be removed";
  const counts = [
    removed ? `${pluralize(removed, "item")} ${dry ? "would be removed" : "removed"}` : null,
    alreadyGone ? `${pluralize(alreadyGone, "item")} already gone` : null,
  ]
    .filter(Boolean)
    .join(" · ");

  return (
    <>
      <div className="flex flex-col items-center text-center">
        {/* The cleaning ring lands here and becomes the checkmark. */}
        <motion.div
          layoutId={UNINSTALL_ACTION}
          transition={spring.bouncy}
          style={{ borderRadius: 999 }}
          className={`flex size-16 items-center justify-center ${ok ? "bg-success text-white" : "bg-fill text-warning"}`}
        >
          <motion.span
            initial={{ scale: 0.3, opacity: 0 }}
            animate={{ scale: 1, opacity: 1 }}
            transition={{ ...spring.bouncy, delay: 0.12 }}
          >
            {ok ? <CheckIcon size={32} strokeWidth={2.4} /> : <AlertIcon size={30} />}
          </motion.span>
        </motion.div>
        <h2 className="mt-4 text-[17px] font-bold tracking-[-0.02em]">{title}</h2>
        {removed > 0 && (
          <motion.p
            initial={{ opacity: 0, y: 6 }}
            animate={{ opacity: 1, y: 0 }}
            transition={{ ...spring.smooth, delay: 0.12 }}
            className="mt-3 text-[28px] font-bold tracking-[-0.03em] tabular-nums"
          >
            <CountUp value={freedBytes} format={(n) => formatBytes(Math.round(n))} />
            <span className="ml-1.5 text-[13px] font-medium tracking-normal text-label-2">
              {dry ? "would be freed" : "freed"}
            </span>
          </motion.p>
        )}
        {counts && <p className="mt-1 text-[13px] text-label-2">{counts}</p>}
        {!dry && removed > 0 && backupNote && <p className="mt-1 text-[12px] text-label-3">{backupNote}</p>}
      </div>

      {notRemoved.length > 0 && (
        <div className="mt-5 rounded-[12px] bg-fill">
          <button
            type="button"
            aria-expanded={open}
            onClick={() => setOpen(!open)}
            className="flex w-full items-center gap-2 px-3 py-2.5 text-left text-[13px]"
          >
            <motion.span animate={{ rotate: open ? 90 : 0 }} transition={spring.snappy} className="text-label-3">
              <ChevronIcon size={14} strokeWidth={2.2} />
            </motion.span>
            <span className="font-semibold">Not removed</span>
            <span className="ml-auto text-label-2">{notRemoved.length}</span>
          </button>
          <AnimatePresence initial={false}>
            {open && (
              <motion.ul
                initial={{ height: 0, opacity: 0 }}
                animate={{ height: "auto", opacity: 1 }}
                exit={{ height: 0, opacity: 0 }}
                transition={spring.smooth}
                className="max-h-[30vh] overflow-y-auto"
              >
                {notRemoved.map((n) => (
                  <li key={n.target} className="border-t border-separator px-3 py-2 select-text">
                    <div className="truncate text-[12px] font-medium" title={n.target}>
                      {n.target}
                    </div>
                    <div className="mt-0.5 text-[11.5px] text-label-2">{n.reason}</div>
                  </li>
                ))}
              </motion.ul>
            )}
          </AnimatePresence>
        </div>
      )}

      {footer ?? (
        <div className="mt-6 flex gap-2.5">
          {onHistory && (
            <Button wide onClick={onHistory}>
              Open History
            </Button>
          )}
          <Button wide variant="primary" onClick={onDone} autoFocus>
            Done
          </Button>
        </div>
      )}
    </>
  );
}
