import { useState, type FormEvent } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { ipc, type HistoryEntry } from "../../lib/ipc";
import { Button } from "../../components/ui/Button";
import { Sheet } from "../../components/ui/Sheet";
import { SearchIcon } from "../../components/icons";
import { LeftoverScanSheet } from "./LeftoverScanSheet";

const field =
  "h-9 w-full rounded-[9px] bg-fill px-3 text-[13px] outline-none transition-shadow duration-200 placeholder:text-label-3 focus:shadow-[0_0_0_3px_color-mix(in_srgb,var(--accent)_35%,transparent)]";

/**
 * Look for the leftovers of an app that isn't listed anywhere: removed outside Wipe,
 * or its History entry deleted. Wipe makes a History entry for the name, then scans.
 */
export function FindByNameSheet({ initialName = "", onClose }: { initialName?: string; onClose: () => void }) {
  const client = useQueryClient();
  const [name, setName] = useState(initialName);
  const [publisher, setPublisher] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [working, setWorking] = useState(false);
  const [target, setTarget] = useState<HistoryEntry | null>(null);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    setWorking(true);
    setError(null);
    ipc
      .scanByName(name, publisher.trim() || null)
      .then((session) => {
        void client.invalidateQueries({ queryKey: ["history"] });
        setTarget({ ...session, backupBytes: 0 });
      })
      .catch((err: unknown) => setError(String(err)))
      .finally(() => setWorking(false));
  };

  if (target) return <LeftoverScanSheet targets={[target]} discardIfUnused onClose={onClose} />;

  return (
    <Sheet label="Look for an app's leftovers" onDismiss={working ? undefined : onClose}>
      <form onSubmit={submit}>
        <div className="flex flex-col items-center text-center">
          <span className="flex size-14 items-center justify-center rounded-full bg-accent/10 text-accent">
            <SearchIcon size={26} />
          </span>
          <h2 className="mt-4 text-[17px] font-bold tracking-[-0.02em]">Look for an app's leftovers</h2>
          <p className="mt-1.5 text-[13px] leading-relaxed text-label-2">
            For an app that's already gone and isn't in Apps or History. Wipe searches folders, the registry and
            shortcuts for its name, and you check what it finds.
          </p>
        </div>
        <label className="mt-5 block text-[12px] font-medium text-label-2">
          App name
          <input
            className={`${field} mt-1`}
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="e.g. Ardia"
            spellCheck={false}
            autoFocus
            required
          />
        </label>
        <label className="mt-3 block text-[12px] font-medium text-label-2">
          Publisher <span className="font-normal text-label-3">(optional, finds its vendor folders too)</span>
          <input
            className={`${field} mt-1`}
            value={publisher}
            onChange={(e) => setPublisher(e.target.value)}
            spellCheck={false}
          />
        </label>
        {error && <p className="mt-3 rounded-[10px] bg-fill px-3 py-2 text-[12px] text-danger select-text">{error}</p>}
        <div className="mt-6 flex gap-2.5">
          <Button wide onClick={onClose} disabled={working}>
            Cancel
          </Button>
          <Button wide variant="primary" type="submit" disabled={working || name.trim().length < 3}>
            {working ? "Starting…" : "Look for leftovers"}
          </Button>
        </div>
      </form>
    </Sheet>
  );
}
