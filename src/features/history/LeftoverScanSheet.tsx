import { useEffect, useRef, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { useQueryClient } from "@tanstack/react-query";
import { ipc, type CleanReport, type Finding, type HistoryEntry, type ScanProgress } from "../../lib/ipc";
import { pluralize, possessive } from "../../lib/format";
import { spring } from "../../lib/motion";
import { useSettings } from "../../lib/settings";
import { Button } from "../../components/ui/Button";
import { Sheet } from "../../components/ui/Sheet";
import { AlertIcon, CheckIcon, SearchIcon } from "../../components/icons";
import { ScanRadar } from "../uninstall/ScanRadar";
import { LeftoverReview } from "../uninstall/LeftoverReview";
import { CleanSummary } from "../uninstall/CleanSummary";
import { SessionIcon } from "./SessionIcon";

/** A finding from one of several sessions; `id` is unique across all of them. */
interface Owned {
  finding: Finding;
  entry: HistoryEntry;
  /** The finding's id in its own session's scan. */
  localId: string;
}

type Stage = "scanning" | "review" | "nothing" | "cleaning" | "summary";

const ID_SEP = "\u0001";

/**
 * Look for what already uninstalled apps left behind, from History: one app, or every
 * app at once. Each app is scanned in turn (its own session), the findings are reviewed
 * together, and each is cleaned in the session it came from, so Undo works per app.
 */
export function LeftoverScanSheet({
  targets,
  discardIfUnused = false,
  onClose: close,
}: {
  targets: HistoryEntry[];
  /** Delete the entry again when nothing was removed (a search by name that found nothing). */
  discardIfUnused?: boolean;
  onClose: () => void;
}) {
  const client = useQueryClient();
  // Once a cleanup was tried, the entry may hold removed items (and their backups) even
  // if the call failed part way: it is kept.
  const cleanAttempted = useRef(false);
  const onClose = () => {
    if (discardIfUnused && !cleanAttempted.current) {
      void Promise.allSettled(targets.map((t) => ipc.historyDelete(t.id))).then(
        () => void client.invalidateQueries({ queryKey: ["history"] }),
      );
    }
    close();
  };
  const { settings } = useSettings();
  const keep = settings?.keepBackups ?? "ask";
  const many = targets.length > 1;

  const [stage, setStage] = useState<Stage>("scanning");
  const [current, setCurrent] = useState(0);
  const [progress, setProgress] = useState<ScanProgress | null>(null);
  const [owned, setOwned] = useState<Map<string, Owned>>(new Map());
  const [skipped, setSkipped] = useState<{ appName: string; reason: string }[]>([]);
  /** Apps actually scanned: Stop leaves the rest out. */
  const [scanned, setScanned] = useState(0);
  const [deep, setDeep] = useState<boolean | null>(null);
  const [report, setReport] = useState<CleanReport | null>(null);
  const [cleanError, setCleanError] = useState<string | null>(null);
  const stop = useRef(false);
  const started = useRef(false);

  const scan = async (deepScan: boolean) => {
    stop.current = false;
    setDeep(deepScan);
    setStage("scanning");
    const found = new Map<string, Owned>();
    const seen = new Set<string>();
    const notes: { appName: string; reason: string }[] = [];
    let checked = 0;
    for (const [i, entry] of targets.entries()) {
      if (stop.current) break;
      setCurrent(i);
      setProgress(null);
      try {
        const findings = await ipc.scanLeftovers(entry.id, deepScan, setProgress);
        checked++;
        for (const f of findings) {
          // The same item can turn up for two apps of one publisher: list it once.
          const key = `${f.kind}|${f.target.toLowerCase()}|${f.label ?? ""}`;
          if (seen.has(key)) continue;
          seen.add(key);
          const id = `${i}${ID_SEP}${f.id}`;
          found.set(id, {
            entry,
            localId: f.id,
            finding: { ...f, id, reason: many ? `${entry.appName} · ${f.reason}` : f.reason },
          });
        }
      } catch (e) {
        notes.push({ appName: entry.appName, reason: String(e) });
      }
    }
    setOwned(found);
    setSkipped(notes);
    setScanned(checked);
    setStage(found.size ? "review" : "nothing");
  };

  useEffect(() => {
    // Strict mode mounts twice in development: scan once.
    if (started.current || !settings) return;
    started.current = true;
    void scan(settings.deepScan);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [settings]);

  const clean = async (ids: string[], confirmed: string[]) => {
    cleanAttempted.current = true;
    setStage("cleaning");
    setCleanError(null);
    const confirmedSet = new Set(confirmed);
    // Each session cleans its own findings, in History order.
    const bySession = new Map<string, { entry: HistoryEntry; ids: string[]; confirmed: string[] }>();
    for (const id of ids) {
      const o = owned.get(id);
      if (!o) continue;
      const group = bySession.get(o.entry.id) ?? { entry: o.entry, ids: [], confirmed: [] };
      group.ids.push(o.localId);
      if (confirmedSet.has(id)) group.confirmed.push(o.localId);
      bySession.set(o.entry.id, group);
    }
    const reports: CleanReport[] = [];
    const failed: CleanReport["notRemoved"] = [];
    for (const { entry, ids: local, confirmed: ok } of bySession.values()) {
      try {
        const r = await ipc.cleanLeftovers(entry.id, local, ok);
        // Only what this cleanup did, not what the uninstall removed earlier.
        reports.push({ ...r, session: { ...r.session, items: r.session.items.slice(entry.items.length) } });
      } catch (e) {
        failed.push({ target: entry.appName, kind: "folder", reason: String(e) });
      }
    }
    void client.invalidateQueries({ queryKey: ["history"] });
    const [first] = reports;
    if (!first) {
      setCleanError(failed.map((f) => `${f.target}: ${f.reason}`).join("\n"));
      setStage("review");
      return;
    }
    setReport({
      session: { ...first.session, items: reports.flatMap((r) => r.session.items) },
      removed: reports.reduce((n, r) => n + r.removed, 0),
      alreadyGone: reports.reduce((n, r) => n + r.alreadyGone, 0),
      freedBytes: reports.reduce((n, r) => n + r.freedBytes, 0),
      notRemoved: [...reports.flatMap((r) => r.notRemoved), ...failed],
    });
    setStage("summary");
  };

  // `targets` is never empty: History opens this sheet for at least one entry.
  const target = targets[Math.min(current, targets.length - 1)] as HistoryEntry;
  const findings = [...owned.values()].map((o) => o.finding);
  const busy = stage === "scanning" || stage === "cleaning";
  const wide = stage === "review" || stage === "summary";
  const apps = new Set([...owned.values()].map((o) => o.entry.id)).size;

  return (
    <Sheet
      label={many ? "Look for leftovers" : `Look for ${possessive(target.appName)} leftovers`}
      onDismiss={busy ? undefined : onClose}
      width={wide ? 580 : 400}
    >
      <AnimatePresence mode="popLayout" initial={false}>
        <motion.div
          key={stage}
          initial={{ opacity: 0, y: 8 }}
          animate={{ opacity: 1, y: 0, transition: spring.smooth }}
          exit={{ opacity: 0, y: -6, transition: spring.snappy }}
        >
          {stage === "scanning" && (
            <>
              <ScanRadar
                icon={<SessionIcon name={target.appName} icon={target.icon} size={44} />}
                title={`Looking for ${possessive(target.appName)} leftovers`}
                subtitle={many ? `App ${current + 1} of ${targets.length}` : undefined}
                progress={progress}
              />
              {many && (
                <div className="mt-5 flex">
                  <Button wide onClick={() => (stop.current = true)}>
                    Stop after this app
                  </Button>
                </div>
              )}
            </>
          )}

          {stage === "review" && (
            <>
              <div className="mb-4 flex items-center gap-3">
                {many ? (
                  <span className="flex size-10 shrink-0 items-center justify-center rounded-full bg-accent/10 text-accent">
                    <SearchIcon size={20} />
                  </span>
                ) : (
                  <SessionIcon name={target.appName} icon={target.icon} size={40} />
                )}
                <div className="min-w-0">
                  <h2 className="text-[17px] font-bold tracking-[-0.02em]">
                    {pluralize(findings.length, "leftover")} found
                  </h2>
                  <p className="text-[12.5px] text-label-2">
                    {many
                      ? `From ${pluralize(apps, "app")} you uninstalled. Safe and Likely items are selected.`
                      : `${target.appName} is uninstalled, but these are still here.`}
                  </p>
                </div>
              </div>
              <Skipped items={skipped} />
              <LeftoverReview
                sessionId={target.id}
                findings={findings}
                dryRun={false}
                backups={keep !== "never"}
                error={cleanError}
                onKeep={onClose}
                onClean={(ids, confirmed) => void clean(ids, confirmed)}
                onScanDeeper={deep ? undefined : () => void scan(true)}
                onReveal={(f) => {
                  const o = owned.get(f.id);
                  if (o) void ipc.revealLeftover(o.entry.id, o.localId);
                }}
              />
            </>
          )}

          {stage === "nothing" && (
            <>
              <div className="flex flex-col items-center text-center">
                <span className="flex size-16 items-center justify-center rounded-full bg-success text-white">
                  <CheckIcon size={32} strokeWidth={2.4} />
                </span>
                <h2 className="mt-4 text-[17px] font-bold tracking-[-0.02em]">Nothing left behind</h2>
                <p className="mt-1.5 text-[13px] leading-relaxed text-label-2">
                  {many
                    ? `Wipe checked ${pluralize(scanned, "app")} and found nothing they left behind.` +
                      (scanned + skipped.length < targets.length
                        ? ` It stopped before the other ${pluralize(targets.length - scanned - skipped.length, "app")}.`
                        : "")
                    : skipped.length
                      ? "Wipe couldn't look this time."
                      : `Wipe found nothing ${target.appName} left behind.`}
                </p>
              </div>
              <div className="mt-4">
                <Skipped items={skipped} />
              </div>
              <div className="mt-6 flex gap-2.5">
                {!deep && scanned > 0 && (
                  <Button wide onClick={() => void scan(true)}>
                    Scan deeper
                  </Button>
                )}
                <Button wide variant="primary" onClick={onClose} autoFocus>
                  Done
                </Button>
              </div>
            </>
          )}

          {stage === "cleaning" && (
            <div className="flex flex-col items-center py-6 text-center">
              <motion.span
                className="size-12 rounded-full border-[3px] border-accent/20 border-t-accent"
                animate={{ rotate: 360 }}
                transition={{ repeat: Infinity, duration: 0.9, ease: "linear" }}
              />
              <h2 className="mt-4 text-[17px] font-bold tracking-[-0.02em]">Removing leftovers</h2>
              <p className="mt-1 text-[13px] text-label-2">
                {keep === "never" ? "Removing…" : "Backing up, then removing…"}
              </p>
            </div>
          )}

          {stage === "summary" && report && (
            <CleanSummary
              report={report}
              title={many ? "Leftovers cleaned up" : undefined}
              backupNote={
                keep === "never"
                  ? "Nothing was backed up, as set in Settings."
                  : "Everything removed is backed up. You can undo it from each app's entry in History."
              }
              onDone={onClose}
            />
          )}
        </motion.div>
      </AnimatePresence>
    </Sheet>
  );
}

/** Apps Wipe could not scan, and why (installed again, History entry gone…). */
function Skipped({ items }: { items: { appName: string; reason: string }[] }) {
  if (items.length === 0) return null;
  return (
    <div className="mb-3 flex flex-col gap-1.5">
      {items.map((s) => (
        <p
          key={s.appName}
          className="flex items-start gap-2 rounded-[10px] bg-warning/10 px-3 py-2 text-left text-[12px] leading-snug select-text"
        >
          <AlertIcon size={15} className="mt-px shrink-0 text-warning" />
          <span>
            <span className="font-medium">{s.appName}</span> wasn't scanned: {s.reason}
          </span>
        </p>
      ))}
    </div>
  );
}
