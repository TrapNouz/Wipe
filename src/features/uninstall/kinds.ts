import { ClockIcon, FolderIcon, GearIcon, KeyIcon, ShieldIcon, ShortcutIcon } from "../../components/icons";
import type { FindingKind, RemovedItem } from "../../lib/ipc";

type Kind = FindingKind | RemovedItem["kind"];

/** How each kind of leftover is shown: icon, name, and what "Show" opens. */
export const kinds: Record<Kind, { icon: typeof FolderIcon; label: string; reveal: string; sized: boolean }> = {
  folder: { icon: FolderIcon, label: "Folder", reveal: "Show in File Explorer", sized: true },
  file: { icon: FolderIcon, label: "File", reveal: "Show in File Explorer", sized: true },
  shortcut: { icon: ShortcutIcon, label: "Shortcut", reveal: "Show in File Explorer", sized: true },
  registryKey: { icon: KeyIcon, label: "Registry key", reveal: "Show in Registry Editor", sized: false },
  registryValue: { icon: KeyIcon, label: "Registry value", reveal: "Show its key in Registry Editor", sized: false },
  service: { icon: GearIcon, label: "Service", reveal: "Open Services", sized: false },
  task: { icon: ClockIcon, label: "Scheduled task", reveal: "Open Task Scheduler", sized: false },
  firewallRule: { icon: ShieldIcon, label: "Firewall rule", reveal: "Open Windows Firewall", sized: false },
};

/**
 * Where an item is and what it is called, for one line in a list: `C:\a\b\Name` gives
 * ["C:\a\b\", "Name"]. A value is shown by its name inside its key; services and rules
 * by their display name.
 */
export function placeAndName(kind: Kind, target: string, label: string | null | undefined): [string, string] {
  if (kind === "registryValue" && label) {
    const key = target.endsWith(`\\${label}`) ? target.slice(0, -label.length - 1) : target;
    return [`${key} › `, label];
  }
  if ((kind === "service" || kind === "firewallRule") && label) return ["", label];
  const i = target.lastIndexOf("\\");
  return i < 0 ? ["", target] : [target.slice(0, i + 1), target.slice(i + 1)];
}
