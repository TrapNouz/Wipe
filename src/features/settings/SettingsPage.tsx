import type { ReactNode } from "react";
import { motion } from "framer-motion";
import { useQuery } from "@tanstack/react-query";
import { inTauri, ipc, type KeepBackups } from "../../lib/ipc";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import { spring } from "../../lib/motion";
import { PageHeader } from "../../components/PageHeader";
import { Switch } from "../../components/ui/Switch";
import { useSettings } from "../../lib/settings";
import { useUpdates } from "../../lib/updater";
import { Button } from "../../components/ui/Button";

const backdropLabel = { mica: "Mica", blur: "Blur", none: "None" } as const;

const keepOptions: { value: KeepBackups; label: string }[] = [
  { value: "ask", label: "Ask" },
  { value: "always", label: "Keep" },
  { value: "never", label: "Never" },
];

const keepDetail: Record<KeepBackups, string> = {
  ask: "Wipe asks whether to keep the backup in History, and says how much space it uses.",
  always: "Backups stay in History so you can undo. They use disk space until you delete them.",
  never: "Nothing is backed up, so removing is faster but can't be undone. History still lists what was removed.",
};

export function SettingsPage() {
  const info = useQuery({ queryKey: ["system-info"], queryFn: ipc.systemInfo, enabled: inTauri });
  const d = info.data;
  const { settings, update, error } = useSettings();

  return (
    <div className="flex flex-col pb-10">
      <PageHeader title="Settings" />
      <div className="flex max-w-2xl flex-col gap-6 px-8">
        <Group title="Safety">
          <ToggleRow
            label="Create a System Restore point before uninstalling"
            detail="Lets you roll Windows back if an uninstaller breaks something. Turn it off to skip System Restore."
            checked={settings?.createRestorePoint ?? true}
            onChange={(v) => update({ createRestorePoint: v })}
            disabled={!settings}
          />
          <ToggleRow
            label="Dry run"
            detail="Go through every step without running uninstallers or removing anything."
            checked={settings?.dryRun ?? false}
            onChange={(v) => update({ dryRun: v })}
            disabled={!settings}
          />
        </Group>
        <Group title="Leftover scan">
          <ToggleRow
            label="Deep scan"
            detail="Also searches the whole registry and folders one level deeper, like an advanced scan. Takes longer and finds more items to check by hand."
            checked={settings?.deepScan ?? false}
            onChange={(v) => update({ deepScan: v })}
            disabled={!settings}
          />
        </Group>
        <Group title="History and backups">
          <div className={`flex items-center justify-between gap-6 px-4 py-3 ${settings ? "" : "opacity-50"}`}>
            <div className="min-w-0">
              <div className="text-[13px]">After an uninstall</div>
              <div className="mt-0.5 text-[12px] text-label-2">{keepDetail[settings?.keepBackups ?? "ask"]}</div>
            </div>
            <SegmentedControl
              id="keep-backups"
              label="After an uninstall"
              value={settings?.keepBackups ?? "ask"}
              options={keepOptions}
              onChange={(v) => update({ keepBackups: v })}
            />
          </div>
        </Group>
        <Group title="Updates">
          <ToggleRow
            label="Check for updates automatically"
            detail="Looks for a new version of Wipe on GitHub when it starts. Nothing installs without your click."
            checked={settings?.checkForUpdates ?? true}
            onChange={(v) => update({ checkForUpdates: v })}
            disabled={!settings}
          />
          <CheckNowRow configured={inTauri ? d?.updatesConfigured : import.meta.env.DEV} />
        </Group>
        {error && <p className="px-1 text-[12px] text-danger">{String(error)}</p>}
        <Group title="About">
          <Row label="Version" value={d ? `Wipe ${d.version}` : "…"} />
          <Row
            label="Administrator"
            value={
              d ? (
                <span className={d.isElevated ? "text-success" : "text-warning"}>
                  {d.isElevated ? "Running as administrator" : "Not elevated"}
                </span>
              ) : (
                "…"
              )
            }
          />
          <Row label="Windows build" value={d ? String(d.osBuild) : "…"} />
          <Row label="Window backdrop" value={d ? backdropLabel[d.backdrop] : "…"} />
        </Group>
        {!inTauri && (
          <p className="px-1 text-[12px] text-label-3">Open Wipe through Tauri to see these values.</p>
        )}
      </div>
    </div>
  );
}

function Group({ title, children }: { title: string; children: ReactNode }) {
  return (
    <motion.section initial={{ opacity: 0, y: 10 }} animate={{ opacity: 1, y: 0 }} transition={spring.smooth}>
      <h2 className="mb-2 px-1 text-[12px] font-semibold text-label-2">{title}</h2>
      <div className="divide-y divide-separator overflow-hidden rounded-(--radius-card) bg-card shadow-(--shadow-card)">
        {children}
      </div>
    </motion.section>
  );
}

function ToggleRow({
  label,
  detail,
  checked,
  onChange,
  disabled,
}: {
  label: string;
  detail: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
}) {
  return (
    <div className={`flex items-center justify-between gap-6 px-4 py-3 ${disabled ? "opacity-50" : ""}`}>
      <div className="min-w-0">
        <div className="text-[13px]">{label}</div>
        <div className="mt-0.5 text-[12px] text-label-2">{detail}</div>
      </div>
      <Switch checked={checked} onChange={disabled ? () => {} : onChange} label="" ariaLabel={label} />
    </div>
  );
}

function CheckNowRow({ configured }: { configured: boolean | undefined }) {
  const { status, check, openSheet } = useUpdates();
  if (configured === false) {
    return (
      <div className="px-4 py-3 text-[12px] text-label-2">
        This build of Wipe has no update signing key, so it can't verify updates and never installs any.
      </div>
    );
  }
  const text = (() => {
    switch (status.state) {
      case "checking":
        return "Checking…";
      case "upToDate":
        return "Wipe is up to date";
      case "available":
      case "downloading":
      case "installing":
        return `Wipe ${status.update.version} is available`;
      case "error":
        return status.update ? `Wipe ${status.update.version} was not installed` : "Couldn't check for updates";
      default:
        return "Not checked yet";
    }
  })();
  const hasUpdate = ["available", "downloading", "installing"].includes(status.state);
  return (
    <div className="flex items-center justify-between gap-6 px-4 py-3">
      <div className="min-w-0">
        <div className="text-[13px]">{text}</div>
        {status.state === "error" && (
          <div className="mt-0.5 truncate text-[12px] text-danger select-text" title={status.message}>
            {status.message}
          </div>
        )}
      </div>
      {hasUpdate ? (
        <Button variant="primary" onClick={openSheet}>
          View update
        </Button>
      ) : (
        <Button onClick={() => void check()} disabled={status.state === "checking" || configured === undefined}>
          Check now
        </Button>
      )}
    </div>
  );
}

function Row({ label, value }: { label: string; value: ReactNode }) {
  return (
    <div className="flex h-11 items-center justify-between px-4 text-[13px]">
      <span>{label}</span>
      <span className="text-label-2">{value}</span>
    </div>
  );
}
