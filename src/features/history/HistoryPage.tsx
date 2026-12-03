import { useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { inTauri, ipc, type HistoryEntry, type UndoResult } from "../../lib/ipc";
import { formatBytes, pluralize, possessive } from "../../lib/format";
import { spring } from "../../lib/motion";
import { PageHeader } from "../../components/PageHeader";
import { EmptyState } from "../../components/EmptyState";
import { Button } from "../../components/ui/Button";
import { Sheet } from "../../components/ui/Sheet";
import { SkeletonRows } from "../../components/ui/Skeleton";
import { CheckIcon, FolderIcon, HistoryIcon, SearchIcon, TrashIcon, UndoIcon } from "../../components/icons";
import { toast } from "../../lib/toast";
import { toneClass, type Tone } from "../uninstall/copy";
import { FindByNameSheet } from "./FindByNameSheet";
import { LeftoverScanSheet } from "./LeftoverScanSheet";
import { scannable, scanTargets } from "./scanTargets";
import { SessionIcon } from "./SessionIcon";

const historyKey = ["history"] as const;

/** Every uninstall Wipe has done, newest first, with Undo for what Wipe removed. */
export function HistoryPage() {
  const history = useQuery({ queryKey: historyKey, queryFn: ipc.historyList });
  const [undoing, setUndoing] = useState<HistoryEntry | null>(null);
  /** An entry to delete, or "all". */
  const [deleting, setDeleting] = useState<HistoryEntry | "all" | null>(null);
  /** Entries to look for leftovers of: one, or every uninstalled app ("Scan all"). */
  const [scanning, setScanning] = useState<HistoryEntry[] | null>(null);
  /** Look for the leftovers of an app that isn't listed anywhere, by name. */
  const [finding, setFinding] = useState(false);
  const entries = history.data ?? [];
  const backupBytes = entries.reduce((sum, e) => sum + e.backupBytes, 0);
  const scanAll = scanTargets(entries);

  return (
    <div className="flex h-full flex-col">
      <PageHeader
        title="History"
        subtitle={
          history.data
            ? entries.length
              ? `${pluralize(entries.length, "uninstall")} · ${formatBytes(backupBytes)} of backups`
              : "Nothing yet"
            : "Loading…"
        }
        actions={
          <>
            <Button onClick={() => setFinding(true)}>
              <SearchIcon size={14} strokeWidth={2} />
              Find by name
            </Button>
            {scanAll.length > 0 && (
              <Button onClick={() => setScanning(scanAll)}>
                <SearchIcon size={14} strokeWidth={2} />
                Scan all for leftovers
              </Button>
            )}
            {entries.length > 0 && (
              <Button onClick={() => setDeleting("all")}>
                <TrashIcon size={14} strokeWidth={2} />
                Delete all
              </Button>
            )}
          </>
        }
      />
      {history.isPending ? (
        <SkeletonRows count={6} />
      ) : history.isError ? (
        <EmptyState icon={HistoryIcon} title="Could not read History" message={String(history.error)} />
      ) : entries.length === 0 ? (
        <EmptyState
          icon={HistoryIcon}
          title="No uninstalls yet"
          message="Every uninstall Wipe performs shows up here, with a backup of anything Wipe removed so you can undo it."
        />
      ) : (
        <ul className="flex flex-col gap-2 px-5 pb-8">
          {entries.map((entry, i) => (
            <HistoryRow
              key={entry.id}
              entry={entry}
              index={i}
              onUndo={() => setUndoing(entry)}
              onDelete={() => setDeleting(entry)}
              onScan={scannable(entry) ? () => setScanning([entry]) : undefined}
            />
          ))}
        </ul>
      )}
      <AnimatePresence>
        {undoing && <UndoSheet key={undoing.id} entry={undoing} onClose={() => setUndoing(null)} />}
        {finding && <FindByNameSheet key="find" onClose={() => setFinding(false)} />}
        {scanning && (
          <LeftoverScanSheet
            key={scanning.map((e) => e.id).join("|")}
            targets={scanning}
            onClose={() => setScanning(null)}
          />
        )}
        {deleting && (
          <DeleteSheet
            key={deleting === "all" ? "all" : deleting.id}
            target={deleting}
            entries={entries}
            onClose={() => setDeleting(null)}
          />
        )}
      </AnimatePresence>
    </div>
  );
}

function badge(e: HistoryEntry): { label: string; tone: Tone } {
  if (e.undoneAt) return { label: "Undone", tone: "neutral" };
  if (e.dryRun) return { label: "Dry run", tone: "neutral" };
  if (e.uninstaller.status === "removed") return { label: "Uninstalled", tone: "success" };
  // An app that left its entry behind, removed by Wipe afterwards.
  if (e.items.some((i) => i.removed && i.kind === "registryKey")) return { label: "Removed", tone: "success" };
  switch (e.uninstaller.status) {
    case "stillInstalled":
      return { label: "Still installed", tone: "warning" };
    case "entryLeftBehind":
      return { label: "Entry left behind", tone: "warning" };
    case "uninstallerMissing":
      return { label: "Uninstaller missing", tone: "warning" };
    case "notInstalled":
      return { label: "Leftovers looked for", tone: "neutral" };
    case "failed":
      return { label: "Failed", tone: "danger" };
    default:
      return { label: "No changes", tone: "neutral" };
  }
}

const canUndo = (e: HistoryEntry) =>
  !e.undoneAt && e.items.some((i) => i.removed && !i.restored && i.backup !== null);

function HistoryRow({
  entry,
  index,
  onUndo,
  onDelete,
  onScan,
}: {
  entry: HistoryEntry;
  index: number;
  onUndo: () => void;
  onDelete: () => void;
  /** Look for what the app left behind; only for apps that were really removed. */
  onScan?: () => void;
}) {
  const b = badge(entry);
  const removed = entry.items.filter((i) => i.removed).length;
  const backedUp = entry.items.filter((i) => i.removed && i.backup !== null).length;
  const unbacked = removed - backedUp;
  const when = new Date(entry.startedAt * 1000).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });

  return (
    <motion.li
      initial={{ opacity: 0, y: 10 }}
      animate={{ opacity: 1, y: 0, transition: { ...spring.smooth, delay: Math.min(index, 12) * 0.03 } }}
      className="flex items-center gap-3 rounded-(--radius-card) bg-card px-4 py-3 shadow-(--shadow-card)"
    >
      <SessionIcon name={entry.appName} icon={entry.icon} />
      <div className="min-w-0 flex-1">
        <div className="truncate text-[13px] font-semibold tracking-[-0.01em]">{entry.appName}</div>
        <div className="mt-0.5 flex items-center gap-1.5 truncate text-[12px] text-label-2">
          <span className={`font-medium ${toneClass[b.tone]}`}>{b.label}</span>
          <span className="text-label-3">·</span>
          <span>{when}</span>
          {removed > 0 && (
            <>
              <span className="text-label-3">·</span>
              <span>
                {backedUp > 0
                  ? `${pluralize(backedUp, "item")} backed up (${formatBytes(entry.backupBytes)})` +
                    (unbacked > 0 ? ` · ${unbacked} without backup` : "")
                  : `${pluralize(removed, "item")} removed · no backup`}
              </span>
            </>
          )}
        </div>
      </div>
      {onScan && (
        <motion.button
          type="button"
          aria-label={`Look for ${possessive(entry.appName)} leftovers`}
          title="Look for leftovers"
          whileTap={{ scale: 0.9 }}
          transition={spring.snappy}
          onClick={onScan}
          className="flex size-8 items-center justify-center rounded-[9px] text-label-2 hover:bg-fill hover:text-accent"
        >
          <SearchIcon size={16} />
        </motion.button>
      )}
      {inTauri && (
        <motion.button
          type="button"
          aria-label="Show backup in File Explorer"
          title="Show backup in File Explorer"
          whileTap={{ scale: 0.9 }}
          transition={spring.snappy}
          onClick={() => void ipc.historyReveal(entry.id)}
          className="flex size-8 items-center justify-center rounded-[9px] text-label-2 hover:bg-fill"
        >
          <FolderIcon size={16} />
        </motion.button>
      )}
      <motion.button
        type="button"
        aria-label={`Delete ${entry.appName} from History`}
        title="Delete from History"
        whileTap={{ scale: 0.9 }}
        transition={spring.snappy}
        onClick={onDelete}
        className="flex size-8 items-center justify-center rounded-[9px] text-label-2 hover:bg-fill hover:text-danger"
      >
        <TrashIcon size={16} />
      </motion.button>
      {canUndo(entry) && (
        <Button variant="secondary" onClick={onUndo}>
          <UndoIcon size={14} strokeWidth={2} />
          Undo
        </Button>
      )}
    </motion.li>
  );
}

function UndoSheet({ entry, onClose }: { entry: HistoryEntry; onClose: () => void }) {
  const client = useQueryClient();
  const undo = useMutation({
    mutationFn: () => ipc.historyUndo(entry.id),
    onSettled: () => void client.invalidateQueries({ queryKey: historyKey }),
  });
  const pending = entry.items.filter((i) => i.removed && !i.restored);
  const count = pending.filter((i) => i.backup !== null).length;
  const unbacked = pending.length - count;
  const stays = (n: number) => (n ? ` ${pluralize(n, "item")} had no backup and ${n === 1 ? "stays" : "stay"} removed.` : "");
  const done: UndoResult | undefined = undo.data;
  const errors = done?.report.errors ?? (undo.error ? [String(undo.error)] : []);

  return (
    <Sheet label={`Undo ${entry.appName}`} onDismiss={undo.isPending ? undefined : onClose}>
      <div className="flex flex-col items-center text-center">
        <AnimatePresence mode="popLayout" initial={false}>
          {done && done.report.errors.length === 0 ? (
            <motion.div
              key="done"
              initial={{ scale: 0.5, opacity: 0 }}
              animate={{ scale: 1, opacity: 1 }}
              transition={spring.bouncy}
              className="flex size-16 items-center justify-center rounded-full bg-success text-white"
            >
              <CheckIcon size={32} strokeWidth={2.4} />
            </motion.div>
          ) : (
            <motion.div key="icon" exit={{ opacity: 0, scale: 0.8 }} transition={spring.snappy}>
              <SessionIcon name={entry.appName} icon={entry.icon} />
            </motion.div>
          )}
        </AnimatePresence>
        <h2 className="mt-4 text-[17px] font-bold tracking-[-0.02em]">
          {done ? (done.report.errors.length ? "Some items could not be restored" : "Restored") : `Undo ${entry.appName}?`}
        </h2>
        <p className="mt-1.5 text-[13px] leading-relaxed text-label-2">
          {done
            ? `${pluralize(done.report.restored, "item")} put back.` +
              (done.report.skippedFiles
                ? ` ${pluralize(done.report.skippedFiles, "file")} already existed and were kept.`
                : "") +
              stays(done.report.notBackedUp)
            : `Wipe puts back the ${pluralize(count, "item")} it backed up. This does not reinstall the app itself.` +
              stays(unbacked)}
        </p>
        {errors.map((e) => (
          <p key={e} className="mt-2 w-full rounded-[10px] bg-fill px-3 py-2 text-left text-[12px] text-danger select-text">
            {e}
          </p>
        ))}
      </div>
      <div className="mt-6 flex gap-2.5">
        {done ? (
          <Button wide variant="primary" onClick={onClose} autoFocus>
            Done
          </Button>
        ) : (
          <>
            <Button wide onClick={onClose} disabled={undo.isPending} autoFocus>
              Cancel
            </Button>
            <Button wide variant="primary" onClick={() => undo.mutate()} disabled={undo.isPending}>
              {undo.isPending ? "Restoring…" : "Undo"}
            </Button>
          </>
        )}
      </div>
    </Sheet>
  );
}

/** Confirm deleting one entry, or all of them. Deleted backups can't be undone. */
function DeleteSheet({
  target,
  entries,
  onClose,
}: {
  target: HistoryEntry | "all";
  entries: HistoryEntry[];
  onClose: () => void;
}) {
  const client = useQueryClient();
  const all = target === "all";
  const bytes = all ? entries.reduce((sum, e) => sum + e.backupBytes, 0) : target.backupBytes;
  const remove = useMutation({
    mutationFn: async () => {
      if (!all) return { freed: await ipc.historyDelete(target.id), errors: [] as string[] };
      const r = await ipc.historyClear();
      return { freed: r.freedBytes, errors: r.errors };
    },
    onSuccess: ({ freed, errors }) => {
      if (errors.length === 0) {
        toast({ tone: "success", title: `Freed ${formatBytes(freed)}`, detail: all ? "History is empty." : undefined });
        onClose();
      }
    },
    onSettled: () => void client.invalidateQueries({ queryKey: historyKey }),
  });
  const errors = remove.data?.errors ?? (remove.error ? [String(remove.error)] : []);

  return (
    <Sheet label={all ? "Delete all History" : `Delete ${target.appName} from History`} onDismiss={remove.isPending ? undefined : onClose}>
      <div className="flex flex-col items-center text-center">
        {all ? (
          <span className="flex size-14 items-center justify-center rounded-full bg-danger/10 text-danger">
            <TrashIcon size={26} />
          </span>
        ) : (
          <SessionIcon name={target.appName} icon={target.icon} />
        )}
        <h2 className="mt-4 text-[17px] font-bold tracking-[-0.02em]">
          {all ? "Delete all History?" : `Delete ${target.appName} from History?`}
        </h2>
        <p className="mt-1.5 text-[13px] leading-relaxed text-label-2">
          {all
            ? `Wipe deletes ${pluralize(entries.length, "entry", "entries")} and ${formatBytes(bytes)} of backups. You won't be able to undo any of these uninstalls.`
            : `Wipe deletes this entry and its ${formatBytes(bytes)} backup. You won't be able to undo this uninstall.`}
        </p>
        {errors.map((e) => (
          <p key={e} className="mt-2 w-full rounded-[10px] bg-fill px-3 py-2 text-left text-[12px] text-danger select-text">
            {e}
          </p>
        ))}
      </div>
      <div className="mt-6 flex gap-2.5">
        <Button wide onClick={onClose} disabled={remove.isPending} autoFocus>
          {errors.length ? "Close" : "Cancel"}
        </Button>
        <Button wide variant="destructive" onClick={() => remove.mutate()} disabled={remove.isPending}>
          {remove.isPending ? "Deleting…" : all ? `Delete ${formatBytes(bytes)}` : "Delete"}
        </Button>
      </div>
    </Sheet>
  );
}
