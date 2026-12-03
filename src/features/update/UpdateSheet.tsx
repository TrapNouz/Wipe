import { motion } from "framer-motion";
import { formatBytes, formatDate } from "../../lib/format";
import { spring } from "../../lib/motion";
import { useUpdates, type AvailableUpdate } from "../../lib/updater";
import { Button } from "../../components/ui/Button";
import { CountUp } from "../../components/ui/CountUp";
import { ProgressRing } from "../../components/ui/ProgressRing";
import { Sheet } from "../../components/ui/Sheet";
import { CheckIcon, WipeMark } from "../../components/icons";

/** Release notes and Install for a new version of Wipe. */
export function UpdateSheet() {
  const { status, install, closeSheet } = useUpdates();
  const update: AvailableUpdate | null =
    status.state === "available" ||
    status.state === "downloading" ||
    status.state === "installing" ||
    status.state === "error"
      ? status.update
      : null;
  if (!update) return null;

  const busy = status.state === "downloading" || status.state === "installing";
  const progress =
    status.state === "downloading" && status.total ? Math.min(1, status.received / status.total) : null;

  return (
    <Sheet label={`Wipe ${update.version}`} onDismiss={busy ? undefined : closeSheet} width={440}>
      <div className="flex flex-col items-center text-center">
        <motion.div initial={{ scale: 0.6, rotate: -8 }} animate={{ scale: 1, rotate: 0 }} transition={spring.bouncy}>
          <WipeMark size={56} />
        </motion.div>
        <h2 className="mt-4 text-[17px] font-bold tracking-[-0.02em]">Wipe {update.version} is available</h2>
        <p className="mt-1 text-[12.5px] text-label-2">
          You have {update.currentVersion}
          {update.date ? ` · released ${formatDate(update.date / 1000)}` : ""}
        </p>
      </div>

      {update.notes && (
        <div className="mt-5 max-h-[34vh] overflow-y-auto rounded-[12px] bg-fill px-4 py-3 text-[12.5px] leading-relaxed whitespace-pre-wrap select-text">
          {update.notes}
        </div>
      )}

      {busy && (
        <motion.div
          className="mt-5 flex flex-col items-center"
          initial={{ opacity: 0, scale: 0.8 }}
          animate={{ opacity: 1, scale: 1 }}
          transition={spring.bouncy}
        >
          <div className="relative flex items-center justify-center">
            <ProgressRing
              progress={status.state === "installing" ? 1 : progress}
              size={64}
              stroke={4.5}
            />
            {progress !== null && status.state === "downloading" && (
              <CountUp
                value={Math.round(progress * 100)}
                format={(n) => `${Math.round(n)}%`}
                className="absolute text-[13px] font-semibold"
              />
            )}
            {status.state === "installing" && (
              <motion.span
                className="absolute text-accent"
                initial={{ scale: 0.3, opacity: 0 }}
                animate={{ scale: 1, opacity: 1 }}
                transition={spring.bouncy}
              >
                <CheckIcon size={24} strokeWidth={2.6} />
              </motion.span>
            )}
          </div>
          <p className="mt-2.5 text-center text-[12px] text-label-2">
            {status.state === "installing"
              ? "Installing. Wipe restarts by itself."
              : status.total
                ? `Downloading ${formatBytes(status.received)} of ${formatBytes(status.total)}`
                : "Downloading…"}
          </p>
        </motion.div>
      )}

      {status.state === "error" && (
        <p className="mt-4 rounded-[10px] bg-fill px-3 py-2 text-[12px] text-danger select-text">
          The update was not installed: {status.message}
        </p>
      )}

      <p className="mt-4 text-center text-[11.5px] text-label-3">
        Wipe checks the update's signature and installs nothing that isn't signed by its developer.
      </p>

      <div className="mt-5 flex gap-2.5">
        <Button wide onClick={closeSheet} disabled={busy} autoFocus>
          Later
        </Button>
        <Button wide variant="primary" onClick={() => void install()} disabled={busy}>
          {status.state === "error" ? "Try again" : "Install and restart"}
        </Button>
      </div>
    </Sheet>
  );
}
