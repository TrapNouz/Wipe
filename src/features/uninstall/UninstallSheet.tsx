import { useEffect, useState, type ReactNode } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { useQuery } from "@tanstack/react-query";
import {
  inTauri,
  ipc,
  type CleanReport,
  type Finding,
  type InstalledApp,
  type RunningProgram,
  type ScanProgress,
  type Session,
  type UninstallPhase,
} from "../../lib/ipc";
import { formatBytes, pluralize } from "../../lib/format";
import { useNavigate } from "../../app/navigation";
import { spring, UNINSTALL_ACTION } from "../../lib/motion";
import { useSettings } from "../../lib/settings";
import { toast } from "../../lib/toast";
import { Button } from "../../components/ui/Button";
import { ProgressRing } from "../../components/ui/ProgressRing";
import { Sheet } from "../../components/ui/Sheet";
import { AlertIcon, CheckIcon, ShieldIcon } from "../../components/icons";
import { AppIcon } from "../apps/AppIcon";
import { canRemoveEntry, canScan, launcherName, outcome, restorePointLine, toneClass } from "./copy";
import { CleanSummary } from "./CleanSummary";
import { LeftoverReview } from "./LeftoverReview";
import { ScanRadar } from "./ScanRadar";

type Stage = "confirm" | "running" | "scanning" | "review" | "cleaning" | "summary" | "result";

/** Show "Stop waiting" once the uninstaller has been open this long. */
const STOP_WAITING_AFTER_MS = 8000;

/**
 * Confirm, run and summarize one uninstall, then look for leftovers and let the user
 * review and remove them. `onClose(changed)` tells the caller whether the app list
 * should be refreshed.
 */
export function UninstallSheet({ app, onClose }: { app: InstalledApp; onClose: (changed: boolean) => void }) {
  const { settings } = useSettings();
  const info = useQuery({ queryKey: ["system-info"], queryFn: ipc.systemInfo, enabled: inTauri });
  const navigate = useNavigate();
  const [stage, setStage] = useState<Stage>("confirm");
  const [phase, setPhase] = useState<UninstallPhase | null>(null);
  const [session, setSession] = useState<Session | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [working, setWorking] = useState(false);
  const [findings, setFindings] = useState<Finding[]>([]);
  const [scanProgress, setScanProgress] = useState<ScanProgress | null>(null);
  /** The last scan searched the whole registry (Settings > Deep scan, or "Scan deeper"). */
  const [scannedDeep, setScannedDeep] = useState(false);
  /** Set once the leftover scan has run (or failed): what to say about it. */
  const [scanNote, setScanNote] = useState<string | null>(null);
  const [cleanError, setCleanError] = useState<string | null>(null);
  const [report, setReport] = useState<CleanReport | null>(null);

  /** Once the app is gone, look for what it left behind. */
  const afterUninstall = (s: Session, deep = settings?.deepScan ?? false) => {
    setSession(s);
    if (!canScan(s)) {
      setStage("result");
      return;
    }
    setStage("scanning");
    setScanProgress(null);
    setScannedDeep(deep);
    ipc
      .scanLeftovers(s.id, deep, setScanProgress)
      .then((found) => {
        setFindings(found);
        if (found.length > 0) {
          setStage("review");
        } else {
          setScanNote("Wipe found no leftovers.");
          setStage("result");
        }
      })
      .catch((e: unknown) => {
        setScanNote(`Wipe couldn't look for leftovers: ${String(e)}`);
        setStage("result");
      });
  };

  const start = () => {
    setStage("running");
    setError(null);
    ipc
      .uninstallApp(app.id, (p) => {
        setPhase(p.phase);
        setSession(p.session);
      })
      .then(afterUninstall)
      .catch((e: unknown) => {
        setError(String(e));
        setStage("result");
      });
  };

  // Is the app open? Checked while the confirm step shows, so closing it by hand is seen too.
  const dryRun = settings?.dryRun ?? false;
  const running = useQuery({
    queryKey: ["app-running", app.id],
    queryFn: () => ipc.appRunning(app.id),
    enabled: stage === "confirm" && !dryRun,
    refetchInterval: 2000,
  });
  const [closing, setClosing] = useState(false);
  const [closeError, setCloseError] = useState<string | null>(null);
  /** The user asked Wipe to close the app: close it, then uninstall. */
  const closeAndStart = () => {
    setClosing(true);
    setCloseError(null);
    ipc
      .closeApp(app.id)
      .then(start)
      .catch((e: unknown) => {
        setCloseError(String(e));
        void running.refetch();
      })
      .finally(() => setClosing(false));
  };

  const act = (fn: () => Promise<Session>, then: (s: Session) => void = setSession) => {
    setWorking(true);
    setError(null);
    fn()
      .then(then)
      .catch((e: unknown) => setError(String(e)))
      .finally(() => setWorking(false));
  };

  const clean = (ids: string[], confirmed: string[]) => {
    if (!session) return;
    setStage("cleaning");
    setCleanError(null);
    ipc
      .cleanLeftovers(session.id, ids, confirmed)
      .then((r) => {
        setReport(r);
        setSession(r.session);
        setStage("summary");
      })
      .catch((e: unknown) => {
        setCleanError(String(e));
        setStage("review");
      });
  };

  const changed = session !== null && !session.dryRun;
  const busy = stage === "running" || stage === "scanning" || stage === "cleaning";

  // What happens to the backup when the sheet closes (Settings > History and backups).
  const keep = settings?.keepBackups ?? "ask";
  const hasBackup = session !== null && !session.dryRun && session.items.some((i) => i.removed && i.backup !== null);
  const askBackup = keep === "ask" && hasBackup;
  const backupNote = {
    ask: null,
    always: "Everything removed is backed up. You can undo it in History.",
    never: "Nothing was backed up, as set in Settings. History still lists what was removed.",
  }[keep];

  /** Close the sheet. With backups off nothing was backed up, so there is nothing to delete. */
  const finish = () => onClose(changed);
  /** "Delete backup" in the ask choice: delete the backup now (History keeps the entry), then close. */
  const discardBackup = () => {
    if (!session) return;
    setWorking(true);
    ipc
      .historyDiscardBackup(session.id)
      .then((freed) => toast({ tone: "success", title: "Backup deleted", detail: `Freed ${formatBytes(freed)}.` }))
      .catch((e: unknown) =>
        toast({ tone: "error", title: "Couldn't delete the backup", detail: `${String(e)} It is still in History.` }),
      )
      .finally(() => onClose(changed));
  };
  const backupChoice =
    askBackup && session ? (
      <BackupChoice sessionId={session.id} working={working} onKeep={finish} onDelete={discardBackup} />
    ) : undefined;
  // Closing without choosing keeps the backup: nothing is lost by accident.
  const dismiss = busy || working ? undefined : finish;
  const wide = stage === "review" || stage === "cleaning" || stage === "summary";

  return (
    <Sheet label={`Uninstall ${app.name}`} onDismiss={dismiss} width={wide ? 580 : 400}>
      <AnimatePresence mode="popLayout" initial={false}>
        <motion.div
          key={stage}
          initial={{ opacity: 0, y: 8 }}
          animate={{ opacity: 1, y: 0, transition: spring.smooth }}
          exit={{ opacity: 0, y: -6, transition: spring.snappy }}
        >
          {stage === "confirm" && (
            <Confirm
              app={app}
              notElevated={info.data?.isElevated === false}
              restorePoint={settings?.createRestorePoint ?? true}
              dryRun={dryRun}
              backups={keep !== "never"}
              running={dryRun ? [] : (running.data ?? [])}
              closing={closing}
              closeError={closeError}
              onCancel={() => onClose(false)}
              onConfirm={start}
              onCloseAndConfirm={closeAndStart}
            />
          )}
          {stage === "running" && (
            <Running
              app={app}
              phase={phase}
              // Until the first update arrives, expect what Settings asks for.
              restorePoint={
                session
                  ? session.restorePoint.status !== "skipped" || phase === "restorePoint"
                  : (settings?.createRestorePoint ?? true) && !(settings?.dryRun ?? false)
              }
            />
          )}
          {stage === "scanning" && session && (
            <ScanRadar app={app} title={outcome(session).title} progress={scanProgress} />
          )}
          {stage === "review" && session && (
            <>
              <ReviewHeader app={app} session={session} findings={findings} />
              <LeftoverReview
                sessionId={session.id}
                findings={findings}
                dryRun={session.dryRun}
                backups={keep !== "never"}
                error={cleanError}
                onKeep={() => {
                  setScanNote("You kept the leftovers.");
                  setStage("result");
                }}
                onClean={clean}
                onScanDeeper={scannedDeep ? undefined : () => afterUninstall(session, true)}
              />
            </>
          )}
          {stage === "cleaning" && session && (
            <Working
              app={app}
              title={session.dryRun ? "Simulating removal" : "Removing leftovers"}
              detail={
                session.dryRun
                  ? "Measuring what would be removed…"
                  : keep === "never"
                    ? "Removing…"
                    : "Backing up, then removing…"
              }
            />
          )}
          {stage === "summary" && report && (
            <CleanSummary
              report={report}
              backupNote={backupNote}
              footer={backupChoice}
              onHistory={() => {
                onClose(changed);
                navigate("history");
              }}
              onDone={finish}
            />
          )}
          {stage === "result" && (
            <Result
              app={app}
              session={session}
              error={error}
              note={scanNote}
              working={working}
              onRemoveEntry={() => act(() => ipc.removeLeftoverEntry(app.id, session?.id ?? null))}
              onRecheck={() =>
                session &&
                act(
                  () => ipc.recheck(session.id),
                  (s) => (canScan(s) ? afterUninstall(s) : setSession(s)),
                )
              }
              backupChoice={backupChoice}
              onDone={finish}
            />
          )}
        </motion.div>
      </AnimatePresence>
    </Sheet>
  );
}

function Header({ app, title, children }: { app: InstalledApp; title: string; children?: ReactNode }) {
  return (
    <div className="flex flex-col items-center text-center">
      <AppIcon app={app} size={64} />
      <h2 className="mt-4 text-[17px] font-bold tracking-[-0.02em]">{title}</h2>
      {children}
    </div>
  );
}

function Confirm({
  app,
  notElevated,
  restorePoint,
  dryRun,
  backups,
  running,
  closing,
  closeError,
  onCancel,
  onConfirm,
  onCloseAndConfirm,
}: {
  app: InstalledApp;
  /** Wipe runs without administrator rights (a development build). */
  notElevated: boolean;
  restorePoint: boolean;
  dryRun: boolean;
  /** False when Settings turns backups off. */
  backups: boolean;
  /** Programs running from the app's folder: the app must be closed first. */
  running: RunningProgram[];
  closing: boolean;
  /** Why closing the app failed. */
  closeError: string | null;
  onCancel: () => void;
  onConfirm: () => void;
  onCloseAndConfirm: () => void;
}) {
  const portable = app.source === "portable";
  const open = running.length > 0;
  const names = [...new Set(running.map((p) => p.name))];
  // A program Wipe couldn't close stops a folder removal, but an uninstaller may still
  // manage (or ask the user itself), so it can be run anyway.
  const anyway = open && closeError !== null && !portable;
  return (
    <>
      <Header app={app} title={`Uninstall ${app.name}?`}>
        <p className="mt-1.5 text-[13px] leading-relaxed text-label-2">
          {portable ? (
            <>
              {app.name} has no uninstaller, so Wipe removes its folder
              {app.sizeBytes ? ` (${formatBytes(app.sizeBytes)})` : ""}.
            </>
          ) : (
            <>
              Wipe runs {app.source === "store" ? "Windows' Store removal" : "the app's own uninstaller"}.
              {app.source !== "store" && " If a window opens, follow its steps."}
            </>
          )}
        </p>
        {portable && app.installLocation && (
          <p className="mt-1 max-w-full truncate text-[12px] text-label-3 select-text" title={app.installLocation}>
            {app.installLocation}
          </p>
        )}
      </Header>
      <div className="mt-5 flex flex-col gap-2">
        <AnimatePresence initial={false}>
          {open && (
            <motion.div
              key="open"
              role="status"
              initial={{ opacity: 0, height: 0 }}
              animate={{ opacity: 1, height: "auto", transition: spring.smooth }}
              exit={{ opacity: 0, height: 0, transition: spring.snappy }}
              className="overflow-hidden"
            >
              <div className="flex items-start gap-2.5 rounded-[10px] bg-warning/10 px-3 py-2.5 text-left text-[12.5px] leading-snug">
                <AlertIcon size={16} className="mt-px shrink-0 text-warning" />
                <span>
                  <span className="font-semibold">{app.name} is open</span>
                  <span className="text-label-2"> ({names.join(", ")})</span>. Close it before
                  uninstalling, or let Wipe close it: windows are asked to close so you can save,
                  background programs are ended.
                  {closeError && <span className="mt-1 block text-danger select-text">{closeError}</span>}
                </span>
              </div>
            </motion.div>
          )}
        </AnimatePresence>
        <Note>
          <ShieldIcon
            size={16}
            className={(portable ? backups : restorePoint) && !dryRun ? "text-success" : "text-label-3"}
          />
          {dryRun
            ? portable
              ? "Nothing is moved in a dry run"
              : "No restore point in a dry run"
            : portable
              ? backups
                ? "The folder is kept as a backup, so you can undo from History"
                : "Backups are off in Settings, so the folder is deleted for good"
              : restorePoint
                ? "A restore point is created first"
                : "Restore points are turned off in Settings"}
        </Note>
        {dryRun && (
          <Note>
            <AlertIcon size={16} className="text-warning" />
            Dry run is on: nothing will be changed
          </Note>
        )}
        {notElevated && (
          <Note>
            <AlertIcon size={16} className="shrink-0 text-warning" />
            Wipe isn't running as administrator, so it can't make a restore point or remove
            leftovers Windows protects
          </Note>
        )}
      </div>
      <div className="mt-6 flex gap-2.5">
        <Button wide onClick={onCancel} disabled={closing} autoFocus>
          Cancel
        </Button>
        {anyway && (
          <Button wide onClick={onConfirm} disabled={closing}>
            Uninstall anyway
          </Button>
        )}
        <Button
          wide
          variant="destructive"
          onClick={open ? onCloseAndConfirm : onConfirm}
          disabled={closing}
          layoutId={UNINSTALL_ACTION}
        >
          {closing ? "Closing…" : dryRun ? "Run dry run" : open ? (anyway ? "Try again" : "Close and uninstall") : "Uninstall"}
        </Button>
      </div>
    </>
  );
}

function Note({ children }: { children: ReactNode }) {
  return <div className="flex items-center gap-2.5 rounded-[10px] bg-fill px-3 py-2.5 text-[12.5px]">{children}</div>;
}

const order: UninstallPhase[] = ["restorePoint", "uninstalling", "verifying", "done"];

function Running({ app, phase, restorePoint }: { app: InstalledApp; phase: UninstallPhase | null; restorePoint: boolean }) {
  // Steam and other launchers uninstall in their own window and keep running: Wipe
  // waits for the game to disappear instead.
  const launcher = launcherName(app.uninstallString ?? app.quietUninstallString);
  const [showStop, setShowStop] = useState(false);
  const [stopping, setStopping] = useState(false);
  useEffect(() => {
    if (phase !== "uninstalling") return;
    const timer = setTimeout(() => setShowStop(true), STOP_WAITING_AFTER_MS);
    return () => clearTimeout(timer);
  }, [phase]);

  const steps: { phase: UninstallPhase; label: string }[] = [
    ...(restorePoint ? [{ phase: "restorePoint" as const, label: "Creating a restore point" }] : []),
    {
      phase: "uninstalling",
      label:
        app.source === "store"
          ? "Removing the package"
          : app.source === "portable"
            ? "Removing the folder"
            : launcher
            ? `Waiting for ${launcher} to remove it`
            : "Running the uninstaller",
    },
    { phase: "verifying", label: "Checking what's left" },
  ];
  const current = phase ? order.indexOf(phase) : -1;
  const done = steps.filter((s) => order.indexOf(s.phase) < current).length;
  const active = steps.some((s) => order.indexOf(s.phase) === current);
  const progress = (done + (active ? 0.4 : 0)) / steps.length;

  return (
    <>
      <Header app={app} title={`Uninstalling ${app.name}`}>
        <p className="mt-1.5 text-[13px] text-label-2">
          {phase === "uninstalling" && app.source !== "store" && app.source !== "portable"
            ? launcher
              ? `Confirm the uninstall in ${launcher}. Wipe continues once it's removed.`
              : "Finish the steps in the uninstaller's window."
            : "This takes a moment."}
        </p>
      </Header>
      <ol className="mt-5 flex flex-col gap-1 rounded-[12px] bg-fill p-2">
        {steps.map((step) => {
          const index = order.indexOf(step.phase);
          const state = current > index ? "done" : current === index ? "active" : "pending";
          return (
            <li key={step.phase} className="flex h-9 items-center gap-3 px-2 text-[13px]">
              <StepMark state={state} />
              <span className={state === "pending" ? "text-label-3" : ""}>{step.label}</span>
            </li>
          );
        })}
      </ol>
      <ActionRing progress={progress} />
      <AnimatePresence>
        {showStop && phase === "uninstalling" && app.source !== "portable" && (
          <motion.div
            initial={{ opacity: 0, y: 6 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0 }}
            transition={spring.smooth}
            className="mt-4 flex items-center justify-between gap-3 text-[12px] text-label-2"
          >
            <span>Uninstaller still open?</span>
            <Button
              variant="plain"
              disabled={stopping}
              onClick={() => {
                setStopping(true);
                void ipc.stopWaiting();
              }}
            >
              Stop waiting
            </Button>
          </motion.div>
        )}
      </AnimatePresence>
    </>
  );
}

function StepMark({ state }: { state: "done" | "active" | "pending" }) {
  return (
    <span className="relative flex size-5 items-center justify-center">
      <AnimatePresence initial={false} mode="popLayout">
        {state === "done" ? (
          <motion.span
            key="done"
            initial={{ scale: 0.4, opacity: 0 }}
            animate={{ scale: 1, opacity: 1 }}
            transition={spring.bouncy}
            className="flex size-5 items-center justify-center rounded-full bg-success text-white"
          >
            <CheckIcon size={13} strokeWidth={2.6} />
          </motion.span>
        ) : state === "active" ? (
          <motion.span
            key="active"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1, rotate: 360 }}
            exit={{ opacity: 0 }}
            transition={{ opacity: spring.snappy, rotate: { repeat: Infinity, ease: "linear", duration: 0.9 } }}
            className="size-[18px] rounded-full border-2 border-accent border-t-transparent"
          />
        ) : (
          <motion.span key="pending" className="size-[18px] rounded-full border-2 border-fill-2" />
        )}
      </AnimatePresence>
    </span>
  );
}

/** The Uninstall button, morphed into a progress ring (`null`: length unknown). */
function ActionRing({ progress }: { progress: number | null }) {
  return (
    <div className="mt-5 flex justify-center">
      <motion.div
        layoutId={UNINSTALL_ACTION}
        transition={spring.smooth}
        style={{ borderRadius: 999 }}
        className="flex size-12 items-center justify-center bg-accent/10"
      >
        <ProgressRing progress={progress} size={40} />
      </motion.div>
    </div>
  );
}

/** A step that takes a moment and reports no progress: cleaning. */
function Working({ app, title, detail }: { app: InstalledApp; title: string; detail: string }) {
  return (
    <>
      <Header app={app} title={title}>
        <p className="mt-1.5 text-[13px] text-label-2">{detail}</p>
      </Header>
      <ActionRing progress={null} />
    </>
  );
}

function ReviewHeader({ app, session, findings }: { app: InstalledApp; session: Session; findings: Finding[] }) {
  const bytes = findings.reduce((sum, f) => sum + f.sizeBytes, 0);
  return (
    <div className="mb-4 flex items-center gap-3">
      <AppIcon app={app} size={44} />
      <div className="min-w-0">
        <h2 className="truncate text-[16px] font-bold tracking-[-0.02em]">{outcome(session).title}</h2>
        <p className="mt-0.5 text-[12.5px] text-label-2">
          Wipe found {pluralize(findings.length, "leftover")} ({formatBytes(bytes)}). Choose what to remove.
        </p>
      </div>
    </div>
  );
}

function Result({
  app,
  session,
  error,
  note,
  working,
  onRemoveEntry,
  onRecheck,
  backupChoice,
  onDone,
}: {
  app: InstalledApp;
  session: Session | null;
  error: string | null;
  /** What happened with the leftover scan, once it ran. */
  note: string | null;
  working: boolean;
  onRemoveEntry: () => void;
  onRecheck: () => void;
  /** "Keep the backup?", shown instead of Done when Settings says to ask. */
  backupChoice?: ReactNode;
  onDone: () => void;
}) {
  const showEntry = session !== null && note === null && canRemoveEntry(session);
  const showRecheck = session?.uninstaller.status === "stillInstalled";
  const o = session
    ? outcome(session)
    : { tone: "danger" as const, title: `Wipe couldn't uninstall ${app.name}`, detail: null };
  const success = o.tone === "success";

  return (
    <>
      <div className="flex flex-col items-center text-center">
        {/* The progress ring lands here and becomes the checkmark. */}
        <motion.div
          layoutId={UNINSTALL_ACTION}
          transition={spring.bouncy}
          style={{ borderRadius: 999 }}
          className={`flex size-16 items-center justify-center ${success ? "bg-success text-white" : "bg-fill " + toneClass[o.tone]}`}
        >
          <motion.span
            initial={{ scale: 0.3, opacity: 0 }}
            animate={{ scale: 1, opacity: 1 }}
            transition={{ ...spring.bouncy, delay: 0.12 }}
          >
            {success ? <CheckIcon size={32} strokeWidth={2.4} /> : <AlertIcon size={30} />}
          </motion.span>
        </motion.div>
        <AnimatePresence mode="popLayout" initial={false}>
          <motion.div
            key={o.title}
            initial={{ opacity: 0, y: 6 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0 }}
            transition={spring.smooth}
          >
            <h2 className="mt-4 text-[17px] font-bold tracking-[-0.02em]">{o.title}</h2>
            {o.detail && <p className="mt-1.5 text-[13px] leading-relaxed text-label-2">{o.detail}</p>}
          </motion.div>
        </AnimatePresence>
      </div>

      {session && (
        <p className="mt-4 flex items-center justify-center gap-1.5 text-[12px] text-label-3">
          <ShieldIcon size={14} />
          {restorePointLine(session.restorePoint)}
        </p>
      )}
      {note && <p className="mt-2 text-center text-[12.5px] text-label-2">{note}</p>}
      {error && <p className="mt-3 rounded-[10px] bg-fill px-3 py-2 text-[12px] text-danger select-text">{error}</p>}

      {(!backupChoice || showEntry || showRecheck) && (
        <div className="mt-6 flex gap-2.5">
          {/* After a scan, a leftover entry was offered in the review instead. */}
          {showEntry && (
            <Button wide onClick={onRemoveEntry} disabled={working}>
              Remove leftover entry
            </Button>
          )}
          {showRecheck && (
            <Button wide onClick={onRecheck} disabled={working}>
              Check again
            </Button>
          )}
          {!backupChoice && (
            <Button wide variant="primary" onClick={onDone} autoFocus>
              Done
            </Button>
          )}
        </div>
      )}
      {backupChoice}
    </>
  );
}

/**
 * Asked when an uninstall made a backup and Settings says to ask: keep it in History
 * (for Undo, using disk space) or delete it now.
 */
function BackupChoice({
  sessionId,
  working,
  onKeep,
  onDelete,
}: {
  sessionId: string;
  working: boolean;
  onKeep: () => void;
  onDelete: () => void;
}) {
  const size = useQuery({ queryKey: ["history-size", sessionId], queryFn: () => ipc.historySize(sessionId) });
  return (
    <motion.div
      initial={{ opacity: 0, y: 6 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ ...spring.smooth, delay: 0.15 }}
      className="mt-5 rounded-[12px] bg-fill p-3.5"
    >
      <p className="text-[13px] font-semibold">Keep the backup in History?</p>
      <p className="mt-1 text-[12.5px] leading-relaxed text-label-2">
        With a backup you can undo this from History. It is not deleted: it stays on this PC and uses{" "}
        <span className="font-medium text-label">{size.data === undefined ? "some" : formatBytes(size.data)}</span>{" "}
        of disk space until you delete it there. Deleting it now frees that space, but you can't undo.
      </p>
      <p className="mt-1.5 text-[11.5px] text-label-3">You can stop being asked in Settings › History and backups.</p>
      <div className="mt-3 flex gap-2.5">
        <Button wide variant="destructive" onClick={onDelete} disabled={working}>
          {working ? "Deleting…" : "Delete backup"}
        </Button>
        <Button wide variant="primary" onClick={onKeep} disabled={working} autoFocus>
          Keep in History
        </Button>
      </div>
    </motion.div>
  );
}
