import type { ReactNode } from "react";
import { motion } from "framer-motion";
import { useQuery } from "@tanstack/react-query";
import { inTauri, ipc } from "../../lib/ipc";
import { spring } from "../../lib/motion";
import { PageHeader } from "../../components/PageHeader";
import { Switch } from "../../components/ui/Switch";
import { useSettings } from "../../lib/settings";

const backdropLabel = { mica: "Mica", blur: "Blur", none: "None" } as const;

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
            label="Create a restore point before uninstalling"
            detail="Lets you roll Windows back if an uninstaller breaks something."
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

function Row({ label, value }: { label: string; value: ReactNode }) {
  return (
    <div className="flex h-11 items-center justify-between px-4 text-[13px]">
      <span>{label}</span>
      <span className="text-label-2">{value}</span>
    </div>
  );
}
