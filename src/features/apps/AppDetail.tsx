import { useEffect, type ReactNode } from "react";
import { motion } from "framer-motion";
import type { InstalledApp } from "../../lib/ipc";
import { formatBytes, formatDate } from "../../lib/format";
import { spring } from "../../lib/motion";
import { TrashIcon, XIcon } from "../../components/icons";
import { Button } from "../../components/ui/Button";
import { AppIcon } from "./AppIcon";

const sourceLabel = { desktop: "Desktop app", store: "Microsoft Store", portable: "Portable" } as const;

/**
 * Detail panel. Its icon shares a layoutId with the list row's icon, so the icon flies
 * from the row into the panel and back.
 */
export function AppDetail({
  app,
  onClose,
  onUninstall,
}: {
  app: InstalledApp;
  onClose: () => void;
  onUninstall: () => void;
}) {
  useEffect(() => {
    // A sheet on top handles its own Escape.
    const onKey = (e: KeyboardEvent) =>
      e.key === "Escape" && !document.querySelector('[aria-modal="true"]') && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const command = app.quietUninstallString ?? app.uninstallString;
  const blocked = app.isSystem
    ? "System components are managed by Windows."
    : app.source === "portable" && !app.installLocation
      ? "Wipe doesn't know this app's folder."
      : null;

  return (
    <>
      <motion.div
        className="absolute inset-0 z-10 bg-black/[0.06] dark:bg-black/30"
        initial={{ opacity: 0 }}
        animate={{ opacity: 1 }}
        exit={{ opacity: 0 }}
        transition={spring.smooth}
        onClick={onClose}
      />
      <motion.aside
        role="dialog"
        aria-label={app.name}
        initial={{ opacity: 0, x: 56 }}
        animate={{ opacity: 1, x: 0, transition: spring.gentle }}
        exit={{ opacity: 0, x: 56, transition: spring.snappy }}
        className="absolute bottom-3 right-3 top-0 z-20 flex w-[380px] flex-col overflow-hidden rounded-(--radius-sheet) bg-card shadow-(--shadow-raised)"
      >
        <div className="flex justify-end p-3">
          <motion.button
            type="button"
            aria-label="Close"
            onClick={onClose}
            whileTap={{ scale: 0.88 }}
            transition={spring.snappy}
            className="flex size-7 items-center justify-center rounded-full bg-fill text-label-2 hover:bg-fill-2"
          >
            <XIcon size={13} strokeWidth={2.2} />
          </motion.button>
        </div>

        <div className="flex flex-col items-center px-6 text-center">
          <AppIcon app={app} size={76} layoutId={`app-icon-${app.id}`} />
          <FadeUp delay={0.06}>
            <h2 className="mt-4 text-[19px] font-bold leading-tight tracking-[-0.02em] select-text">{app.name}</h2>
            <p className="mt-1 text-[13px] text-label-2">{app.publisher ?? "Unknown publisher"}</p>
            <div className="mt-3 flex justify-center gap-1.5">
              <Badge>{sourceLabel[app.source]}</Badge>
              {app.isSystem && <Badge>System component</Badge>}
            </div>
          </FadeUp>
        </div>

        <FadeUp delay={0.12} className="min-h-0 flex-1 overflow-y-auto px-4 pb-4 pt-6">
          <dl className="divide-y divide-separator overflow-hidden rounded-[12px] bg-fill">
            <Row label="Version" value={app.version ?? "—"} />
            <Row label="Installed" value={formatDate(app.installDate)} />
            <Row label="Size" value={formatBytes(app.sizeBytes)} />
            <Row
              label="Location"
              value={
                app.installLocation ? (
                  <span className="break-all select-text">
                    {app.installLocation}
                    {app.locationInferred && <span className="text-label-3"> (guessed)</span>}
                  </span>
                ) : (
                  "Unknown"
                )
              }
            />
            {app.packageFullName && <Row label="Package" value={<span className="break-all select-text">{app.packageFullName}</span>} />}
            {app.registryKeys.length > 0 && (
              <Row label="Registry" value={`${app.registryKeys.length} uninstall ${app.registryKeys.length === 1 ? "entry" : "entries"}`} />
            )}
          </dl>

          {command && (
            <div className="mt-4">
              <div className="mb-1.5 px-1 text-[11px] font-semibold text-label-3">Uninstall command</div>
              <code className="block break-all rounded-[10px] bg-fill px-3 py-2 font-mono text-[11px] leading-relaxed text-label-2 select-text">
                {command}
              </code>
            </div>
          )}
        </FadeUp>

        <FadeUp delay={0.16} className="border-t border-separator p-4">
          <Button variant="destructive" wide onClick={onUninstall} disabled={blocked !== null}>
            <TrashIcon size={15} strokeWidth={2} />
            Uninstall
          </Button>
          {blocked && <p className="mt-2 text-center text-[11.5px] text-label-3">{blocked}</p>}
        </FadeUp>
      </motion.aside>
    </>
  );
}

function FadeUp({ delay, className, children }: { delay: number; className?: string; children: ReactNode }) {
  return (
    <motion.div
      initial={{ opacity: 0, y: 10 }}
      animate={{ opacity: 1, y: 0, transition: { ...spring.smooth, delay } }}
      className={className}
    >
      {children}
    </motion.div>
  );
}

function Badge({ children }: { children: ReactNode }) {
  return <span className="rounded-full bg-fill px-2.5 py-1 text-[11px] font-medium text-label-2">{children}</span>;
}

function Row({ label, value }: { label: string; value: ReactNode }) {
  return (
    <div className="flex gap-4 px-3.5 py-2.5 text-[12.5px]">
      <dt className="w-20 shrink-0 text-label-2">{label}</dt>
      <dd className="min-w-0 flex-1 text-right">{value}</dd>
    </div>
  );
}
