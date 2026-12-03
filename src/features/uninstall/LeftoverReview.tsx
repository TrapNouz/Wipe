import { useMemo, useState, type ReactNode } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { inTauri, ipc, type Finding, type Tier } from "../../lib/ipc";
import { formatBytes, pluralize } from "../../lib/format";
import { spring } from "../../lib/motion";
import { Button } from "../../components/ui/Button";
import { Checkbox } from "../../components/ui/Checkbox";
import { AlertIcon, ChevronIcon, RevealIcon, SearchIcon } from "../../components/icons";
import { kinds, placeAndName } from "./kinds";

/** Above this, Wipe asks before backing everything up. */
const LARGE_BACKUP_BYTES = 2 * 1024 ** 3;

const tiers: { tier: Tier; title: string; detail: string; tone: string }[] = [
  { tier: "safe", title: "Safe", detail: "Recorded by the app, or points into its folders", tone: "text-success" },
  { tier: "likely", title: "Likely", detail: "Named after the app", tone: "text-accent" },
  {
    tier: "risky",
    title: "Risky",
    detail: "Similar names, vendor folders and your own files. Check each one.",
    tone: "text-warning",
  },
];

/**
 * The leftover review: findings grouped by tier, Safe and Likely checked. Checking a
 * Risky item asks first; above 2 GB of backups, removing asks first too.
 */
export function LeftoverReview({
  sessionId,
  findings,
  dryRun,
  backups = true,
  error,
  onKeep,
  onClean,
  onScanDeeper,
  onReveal,
}: {
  sessionId: string;
  /** Replaces the default reveal (by `sessionId`), when findings come from several sessions. */
  onReveal?: (f: Finding) => void;
  findings: Finding[];
  dryRun: boolean;
  /** False when Settings turns backups off: removing can't be undone. */
  backups?: boolean;
  error: string | null;
  onKeep: () => void;
  onClean: (ids: string[], confirmed: string[]) => void;
  /** Shown when the scan was not deep: run it again over the whole registry. */
  onScanDeeper?: () => void;
}) {
  const [selected, setSelected] = useState<ReadonlySet<string>>(
    () => new Set(findings.filter((f) => f.tier !== "risky" && !f.needsAdmin).map((f) => f.id)),
  );
  const adminOnly = findings.filter((f) => f.needsAdmin).length;
  const [confirmed, setConfirmed] = useState<ReadonlySet<string>>(new Set());
  const [asking, setAsking] = useState<string | null>(null);
  const [askLarge, setAskLarge] = useState(false);

  const chosen = useMemo(() => findings.filter((f) => selected.has(f.id)), [findings, selected]);
  const bytes = chosen.reduce((sum, f) => sum + f.sizeBytes, 0);

  const toggle = (f: Finding, on: boolean) => {
    if (on && f.needsAdmin) return;
    if (on && f.tier === "risky" && !confirmed.has(f.id)) {
      setAsking(f.id);
      return;
    }
    setSelected((s) => toggled(s, f.id, on));
    if (!on) setConfirmed((c) => toggled(c, f.id, false));
  };
  const confirmRisky = (id: string) => {
    setConfirmed((c) => toggled(c, id, true));
    setSelected((s) => toggled(s, id, true));
    setAsking(null);
  };
  const clean = () => {
    if (!dryRun && backups && bytes > LARGE_BACKUP_BYTES && !askLarge) {
      setAskLarge(true);
      return;
    }
    onClean(
      chosen.map((f) => f.id),
      chosen.filter((f) => confirmed.has(f.id)).map((f) => f.id),
    );
  };

  return (
    <>
      {adminOnly > 0 && (
        <p className="mb-3 flex items-start gap-2 rounded-[10px] bg-warning/10 px-3 py-2 text-[12px] leading-snug">
          <AlertIcon size={15} className="mt-px shrink-0 text-warning" />
          <span>
            Wipe isn't running as administrator, so it can't remove {pluralize(adminOnly, "item")} below. Run Wipe as
            administrator to remove {adminOnly === 1 ? "it" : "them"} too.
          </span>
        </p>
      )}
      <div className="-mx-6 max-h-[52vh] overflow-y-auto px-6">
        {tiers.map((t) => {
          const items = findings.filter((f) => f.tier === t.tier);
          if (items.length === 0) return null;
          return (
            <Group key={t.tier} title={t.title} detail={t.detail} tone={t.tone} items={items} selected={selected}>
              {items.map((f) => (
                <Row
                  key={f.id}
                  finding={f}
                  checked={selected.has(f.id)}
                  asking={asking === f.id}
                  onToggle={(on) => toggle(f, on)}
                  onConfirm={() => confirmRisky(f.id)}
                  onCancelAsk={() => setAsking(null)}
                  backups={backups && !dryRun}
                  onReveal={
                    inTauri
                      ? () => (onReveal ? onReveal(f) : void ipc.revealLeftover(sessionId, f.id))
                      : undefined
                  }
                />
              ))}
            </Group>
          );
        })}
        {onScanDeeper && (
          <button
            type="button"
            onClick={onScanDeeper}
            className="mt-3 flex w-full items-center gap-2.5 rounded-[12px] px-3 py-2.5 text-left text-[12.5px] hover:bg-fill"
          >
            <SearchIcon size={16} className="shrink-0 text-accent" />
            <span className="min-w-0 flex-1">
              <span className="font-medium text-accent">Scan deeper</span>
              <span className="text-label-2">
                {" "}
                · Also search the whole registry and folders one level down. Slower, and finds more items to check.
              </span>
            </span>
          </button>
        )}
      </div>

      {error && <p className="mt-3 rounded-[10px] bg-fill px-3 py-2 text-[12px] text-danger select-text">{error}</p>}

      <AnimatePresence mode="popLayout" initial={false}>
        {askLarge ? (
          <motion.div
            key="large"
            initial={{ opacity: 0, y: 6 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -4 }}
            transition={spring.smooth}
            className="mt-4 rounded-[12px] bg-warning/10 p-3"
          >
            <p className="flex items-start gap-2 text-[12.5px] leading-relaxed">
              <AlertIcon size={16} className="mt-0.5 shrink-0 text-warning" />
              Wipe backs up {formatBytes(bytes)} before removing it, so you can undo. That needs as much free
              space and takes a while.
            </p>
            <div className="mt-3 flex gap-2.5">
              <Button wide onClick={() => setAskLarge(false)} autoFocus>
                Back
              </Button>
              <Button wide variant="destructive" onClick={clean}>
                Back up and remove
              </Button>
            </div>
          </motion.div>
        ) : (
          <motion.div
            key="footer"
            initial={{ opacity: 0, y: 6 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -4 }}
            transition={spring.smooth}
            className="mt-4"
          >
            <p className="text-center text-[12px] text-label-2">
              {chosen.length
                ? `${pluralize(chosen.length, "item")} selected · ${formatBytes(bytes)}${dryRun ? "" : backups ? " · backed up first" : " · not backed up"}`
                : "Nothing selected"}
            </p>
            <div className="mt-3 flex gap-2.5">
              <Button wide onClick={onKeep}>
                Keep all
              </Button>
              <Button wide variant="destructive" onClick={clean} disabled={chosen.length === 0}>
                {dryRun ? "Simulate removal" : `Remove ${pluralize(chosen.length, "item")}`}
              </Button>
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </>
  );
}

function toggled(set: ReadonlySet<string>, id: string, on: boolean): ReadonlySet<string> {
  const next = new Set(set);
  if (on) next.add(id);
  else next.delete(id);
  return next;
}

function Group({
  title,
  detail,
  tone,
  items,
  selected,
  children,
}: {
  title: string;
  detail: string;
  tone: string;
  items: Finding[];
  selected: ReadonlySet<string>;
  children: ReactNode;
}) {
  const [open, setOpen] = useState(true);
  const count = items.filter((f) => selected.has(f.id)).length;
  return (
    <section className="mt-3 first:mt-0">
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
        className="flex w-full items-center gap-2 rounded-[8px] py-1.5 text-left"
      >
        <motion.span animate={{ rotate: open ? 90 : 0 }} transition={spring.snappy} className="text-label-3">
          <ChevronIcon size={14} strokeWidth={2.2} />
        </motion.span>
        <span className={`text-[13px] font-semibold ${tone}`}>{title}</span>
        <span className="min-w-0 flex-1 truncate text-[12px] text-label-3">{detail}</span>
        <span className="text-[12px] tabular-nums text-label-2">
          {count} of {items.length}
        </span>
      </button>
      <AnimatePresence initial={false}>
        {open && (
          <motion.ul
            initial={{ height: 0, opacity: 0 }}
            animate={{ height: "auto", opacity: 1 }}
            exit={{ height: 0, opacity: 0 }}
            transition={spring.smooth}
            className="overflow-hidden rounded-[12px] bg-fill"
          >
            {children}
          </motion.ul>
        )}
      </AnimatePresence>
    </section>
  );
}

function Row({
  finding: f,
  checked,
  asking,
  onToggle,
  onConfirm,
  onCancelAsk,
  onReveal,
  backups,
}: {
  finding: Finding;
  checked: boolean;
  asking: boolean;
  backups: boolean;
  onToggle: (on: boolean) => void;
  onConfirm: () => void;
  onCancelAsk: () => void;
  onReveal?: () => void;
}) {
  const kind = kinds[f.kind];
  const Icon = kind.icon;
  const [parent, name] = placeAndName(f.kind, f.target, f.label);
  const title = f.label && f.label !== name ? `${f.label} · ${f.target}` : `${kind.label}: ${f.target}`;
  return (
    <li className="border-b border-separator last:border-b-0">
      <div className="flex items-center gap-3 px-3 py-2.5">
        <Checkbox
          checked={checked}
          onChange={onToggle}
          disabled={f.needsAdmin}
          ariaLabel={f.needsAdmin ? `${f.target} needs administrator rights` : `Remove ${f.target}`}
        />
        <Icon size={17} className="shrink-0 text-label-2" />
        <div className="min-w-0 flex-1" title={title}>
          <div className="flex min-w-0 text-[12.5px]">
            {/* The folder part is cut from the left so the name always shows. */}
            <span dir="rtl" className="min-w-0 truncate text-label-3">
              <bdi>{parent}</bdi>
            </span>
            <span className="shrink-0 font-medium">{name}</span>
          </div>
          <div className="mt-0.5 truncate text-[11.5px] text-label-2">
            {f.needsAdmin ? <span className="text-warning">Needs administrator rights · </span> : null}
            {f.reason}
          </div>
        </div>
        {kind.sized && (
          <span className="shrink-0 text-[12px] tabular-nums text-label-2">{formatBytes(f.sizeBytes)}</span>
        )}
        {onReveal && (
          <motion.button
            type="button"
            aria-label={kind.reveal}
            title={kind.reveal}
            whileTap={{ scale: 0.88 }}
            transition={spring.snappy}
            onClick={onReveal}
            className="flex size-7 shrink-0 items-center justify-center rounded-[8px] text-label-2 hover:bg-fill-2"
          >
            <RevealIcon size={15} />
          </motion.button>
        )}
      </div>
      <AnimatePresence initial={false}>
        {asking && (
          <motion.div
            initial={{ height: 0, opacity: 0 }}
            animate={{ height: "auto", opacity: 1 }}
            exit={{ height: 0, opacity: 0 }}
            transition={spring.smooth}
            className="overflow-hidden"
          >
            <div className="mx-3 mb-3 rounded-[10px] bg-warning/10 p-3" role="alertdialog" aria-label="Confirm">
              <p className="text-[12.5px] leading-relaxed">
                <span className="font-semibold">Remove {name}?</span>{" "}
                {f.userData
                  ? "It is in your own files and may hold your work."
                  : "Wipe is not sure it belonged to this app."}{" "}
                {backups
                  ? "Wipe keeps a backup you can restore from History."
                  : "Backups are off in Settings, so this can't be undone."}
              </p>
              <div className="mt-2.5 flex gap-2">
                <Button onClick={onCancelAsk} autoFocus>
                  Keep it
                </Button>
                <Button variant="destructive" onClick={onConfirm}>
                  Remove it
                </Button>
              </div>
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </li>
  );
}
