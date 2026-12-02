import type { ReactNode } from "react";
import { motion } from "framer-motion";
import { useQuery } from "@tanstack/react-query";
import { inTauri, ipc } from "../../lib/ipc";
import { spring } from "../../lib/motion";
import { PageHeader } from "../../components/PageHeader";

const backdropLabel = { mica: "Mica", blur: "Blur", none: "None" } as const;

export function SettingsPage() {
  const info = useQuery({ queryKey: ["system-info"], queryFn: ipc.systemInfo, enabled: inTauri });
  const d = info.data;

  return (
    <div className="flex flex-col pb-10">
      <PageHeader title="Settings" />
      <div className="flex max-w-2xl flex-col gap-6 px-8">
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

function Row({ label, value }: { label: string; value: ReactNode }) {
  return (
    <div className="flex h-11 items-center justify-between px-4 text-[13px]">
      <span>{label}</span>
      <span className="text-label-2">{value}</span>
    </div>
  );
}
