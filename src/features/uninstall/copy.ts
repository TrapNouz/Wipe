import type { RestorePoint, Session } from "../../lib/ipc";

export type Tone = "success" | "warning" | "danger" | "neutral";

/** Headline and explanation for how an uninstall ended. */
export function outcome(s: Session): { tone: Tone; title: string; detail: string | null } {
  const name = s.appName;
  const entryRemoved = s.items.some((i) => i.kind === "registryKey" && i.removed);
  switch (s.uninstaller.status) {
    case "removed":
      return { tone: "success", title: `${name} was uninstalled`, detail: s.uninstaller.message };
    case "dryRun":
      return {
        tone: "neutral",
        title: "Dry run finished",
        detail: "Nothing was changed. Turn off dry run in Settings to uninstall for real.",
      };
    case "entryLeftBehind":
      return entryRemoved
        ? { tone: "success", title: `${name} was removed`, detail: "Its leftover entry was removed. You can undo this in History." }
        : {
            tone: "warning",
            title: `${name} left its entry behind`,
            detail: "Its folder is gone, but it is still listed. Wipe can remove the entry and keep a backup.",
          };
    case "uninstallerMissing":
      return entryRemoved
        ? { tone: "success", title: `${name} was removed`, detail: "Its leftover entry was removed. You can undo this in History." }
        : {
            tone: "warning",
            title: `${name}'s uninstaller is missing`,
            detail: "The file its entry points to no longer exists. Wipe can remove the entry and keep a backup.",
          };
    case "stillInstalled":
      return { tone: "warning", title: `${name} is still installed`, detail: s.uninstaller.message };
    case "noUninstaller":
      return { tone: "neutral", title: `${name} has no uninstaller`, detail: s.uninstaller.message };
    case "failed":
      return { tone: "danger", title: `Wipe couldn't uninstall ${name}`, detail: s.uninstaller.message };
    case "notRun":
      return { tone: "neutral", title: "Nothing ran", detail: s.uninstaller.message };
    case "notInstalled":
      return { tone: "neutral", title: `${name} isn't installed`, detail: "Wipe looked for its leftovers by name." };
  }
}

/** One line about the restore point. */
export function restorePointLine(rp: RestorePoint): string {
  switch (rp.status) {
    case "created":
      return "Restore point created";
    case "reused":
      return `Windows reused its restore point from ${new Date(rp.createdAt * 1000).toLocaleString(undefined, {
        dateStyle: "medium",
        timeStyle: "short",
      })}`;
    case "skipped":
    case "failed":
      return `No restore point: ${rp.reason.charAt(0).toLowerCase()}${rp.reason.slice(1)}`;
  }
}

/** Mirrors `scan::can_scan`: leftovers are looked for only once the app is gone. */
export function canScan(s: Session): boolean {
  const done = ["removed", "entryLeftBehind", "uninstallerMissing", "dryRun"].includes(s.uninstaller.status);
  return done && s.undoneAt === null;
}

/** Whether Wipe may offer to remove the entry the app left behind. */
export function canRemoveEntry(s: Session): boolean {
  const leftover = s.uninstaller.status === "entryLeftBehind" || s.uninstaller.status === "uninstallerMissing";
  return leftover && !s.items.some((i) => i.kind === "registryKey");
}

export const toneClass: Record<Tone, string> = {
  success: "text-success",
  warning: "text-warning",
  danger: "text-danger",
  neutral: "text-label-2",
};

const launchers: Record<string, string> = { steam: "Steam", uplay: "Ubisoft Connect" };

/**
 * The launcher that uninstalls an app (`steam.exe steam://uninstall/123` -> "Steam"), or
 * null for an ordinary uninstaller. Mirrors `uninstall::command::launcher_url`.
 */
export function launcherName(uninstallString: string | null): string | null {
  const scheme = uninstallString?.match(/(?:^|[\s"])([a-z][a-z0-9+.-]*):\/\/uninstall/i)?.[1]?.toLowerCase();
  if (!scheme || ["http", "https", "file"].includes(scheme)) return null;
  return launchers[scheme] ?? scheme.charAt(0).toUpperCase() + scheme.slice(1);
}
