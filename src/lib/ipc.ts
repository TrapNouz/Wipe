import { Channel, invoke, isTauri } from "@tauri-apps/api/core";

export const inTauri = isTauri();

/** Mirrors `system::SystemInfo` in src-tauri/src/system.rs. */
export interface SystemInfo {
  version: string;
  isElevated: boolean;
  osBuild: number;
  backdrop: "mica" | "blur" | "none";
  /** False when this build has no updater public key: it never installs updates. */
  updatesConfigured: boolean;
}

export type AppSource = "desktop" | "store" | "portable";

/** Mirrors `apps::model::InstalledApp` in src-tauri/src/apps/model.rs. */
export interface InstalledApp {
  id: string;
  name: string;
  publisher: string | null;
  version: string | null;
  /** Unix seconds. */
  installDate: number | null;
  sizeBytes: number | null;
  installLocation: string | null;
  locationInferred: boolean;
  source: AppSource;
  isSystem: boolean;
  uninstallString: string | null;
  quietUninstallString: string | null;
  productCode: string | null;
  registryKeys: string[];
  packageFullName: string | null;
  packageFamilyName: string | null;
}

export interface SizeUpdate {
  id: string;
  sizeBytes: number;
}

/** Mirrors `clean::session::RestorePoint`. */
export type RestorePoint =
  | { status: "skipped"; reason: string }
  | { status: "created"; sequence: number }
  | { status: "reused"; sequence: number; createdAt: number }
  | { status: "failed"; reason: string };

/** Mirrors `clean::session::UninstallStatus`. */
export type UninstallStatus =
  | "notRun"
  | "dryRun"
  | "removed"
  | "stillInstalled"
  | "entryLeftBehind"
  | "uninstallerMissing"
  | "noUninstaller"
  | "failed"
  /** Looked for by name: the app was not installed, only its leftovers were looked for. */
  | "notInstalled";

export interface RemovedItem {
  kind: "registryKey" | "registryValue" | "file" | "folder" | "service" | "task" | "firewallRule";
  target: string;
  /** A readable name when the target is not one (a value's name, a rule's name). */
  label: string | null;
  backup: string | null;
  sizeBytes: number;
  removed: boolean;
  restored: boolean;
  error: string | null;
}

/** Mirrors `clean::session::Session`: one uninstall, as recorded in History. */
export interface Session {
  id: string;
  appId: string;
  appName: string;
  publisher: string | null;
  version: string | null;
  source: AppSource;
  icon: string | null;
  installLocation: string | null;
  locationInferred: boolean;
  registryKeys: string[];
  startedAt: number;
  finishedAt: number | null;
  dryRun: boolean;
  restorePoint: RestorePoint;
  uninstaller: {
    status: UninstallStatus;
    command: string | null;
    exitCode: number | null;
    message: string | null;
  };
  items: RemovedItem[];
  undoneAt: number | null;
}

export type UninstallPhase = "restorePoint" | "uninstalling" | "verifying" | "done";

export interface UninstallProgress {
  phase: UninstallPhase;
  session: Session;
}

export interface HistoryEntry extends Session {
  backupBytes: number;
}

/** A program running from an app's folder. */
export interface RunningProgram {
  pid: number;
  /** File name, as Task Manager shows it (`wsmd.exe`). */
  name: string;
  path: string;
}

export interface UndoResult {
  session: Session;
  /** `notBackedUp`: removed items without a backup, which stay removed. */
  report: { restored: number; skippedFiles: number; notBackedUp: number; errors: string[] };
}

/** Mirrors `scan::Tier`: how sure Wipe is that a leftover belonged to the app. */
export type Tier = "safe" | "likely" | "risky";

export type FindingKind =
  | "folder"
  | "shortcut"
  | "registryKey"
  | "registryValue"
  | "service"
  | "task"
  | "firewallRule";

/** Mirrors `scan::Finding`: one leftover in the review. */
export interface Finding {
  id: string;
  kind: FindingKind;
  target: string;
  tier: Tier;
  reason: string;
  sizeBytes: number;
  /** In the user's own folders (Documents, Pictures…). Always Risky. */
  userData: boolean;
  /** Wipe runs without administrator rights and Windows would refuse to remove it. */
  needsAdmin: boolean;
  /** What to call it when `target` is not readable: a value's name, a service's display name. */
  label: string | null;
}

/** Mirrors `scan::ScanProgress`. `found` counts candidates before the safety check. */
export interface ScanProgress {
  area: string;
  checked: number;
  found: number;
}

/** Mirrors `scan::CleanReport`. */
export interface CleanReport {
  session: Session;
  removed: number;
  alreadyGone: number;
  freedBytes: number;
  notRemoved: { target: string; kind: FindingKind; reason: string }[];
}

/** Mirrors `settings::KeepBackups`: what happens to a backup once an uninstall is finished. */
export type KeepBackups = "ask" | "always" | "never";

/** Mirrors `settings::Settings`. */
export interface Settings {
  createRestorePoint: boolean;
  dryRun: boolean;
  checkForUpdates: boolean;
  keepBackups: KeepBackups;
  /** Also search the whole registry and deeper folders (slower). */
  deepScan: boolean;
}

/** Mirrors `commands::history::ClearResult`. */
export interface ClearResult {
  deleted: number;
  freedBytes: number;
  errors: string[];
}

/** In `npm run dev` outside Tauri, serve sample data so the UI can be checked in a browser. */
const useMock = !inTauri && import.meta.env.DEV;
const mock = () => import("./mock");

/** Typed wrappers around the Rust commands. All backend calls go through here. */
export const ipc = {
  systemInfo: () => invoke<SystemInfo>("system_info"),

  listApps: async (): Promise<InstalledApp[]> =>
    useMock ? (await mock()).mockListApps() : invoke<InstalledApp[]>("list_apps"),

  appIcon: async (id: string): Promise<string | null> =>
    useMock ? null : invoke<string | null>("app_icon", { id }),

  /** Measure folders of apps without a size; `onSize` fires as each one finishes. */
  measureSizes: async (onSize: (update: SizeUpdate) => void): Promise<void> => {
    if (useMock) return (await mock()).mockMeasureSizes(onSize);
    const channel = new Channel<SizeUpdate>();
    channel.onmessage = onSize;
    return invoke<void>("measure_sizes", { onSize: channel });
  },

  /** Uninstall an app; `onProgress` fires as each phase starts. Resolves with the result. */
  uninstallApp: async (id: string, onProgress: (p: UninstallProgress) => void): Promise<Session> => {
    if (useMock) return (await mock()).mockUninstall(id, onProgress);
    const channel = new Channel<UninstallProgress>();
    channel.onmessage = onProgress;
    return invoke<Session>("uninstall_app", { id, onProgress: channel });
  },

  /** Programs running from the app's folder (the app itself, a background process). */
  appRunning: async (id: string): Promise<RunningProgram[]> =>
    useMock ? (await mock()).mockAppRunning(id) : invoke<RunningProgram[]>("app_running", { id }),

  /** Close the programs running from the app's folder; fails naming any still open. */
  closeApp: async (id: string): Promise<void> =>
    useMock ? (await mock()).mockCloseApp(id) : invoke<void>("close_app", { id }),

  /** Stop waiting for the running uninstaller (it stays open). */
  stopWaiting: async (): Promise<void> =>
    useMock ? (await mock()).mockStopWaiting() : invoke<void>("uninstall_stop_waiting"),

  recheck: async (sessionId: string): Promise<Session> =>
    useMock ? (await mock()).mockRecheck(sessionId) : invoke<Session>("uninstall_recheck", { sessionId }),

  /** Remove the uninstall entry an app left behind (backed up, undoable from History). */
  removeLeftoverEntry: async (appId: string, sessionId: string | null): Promise<Session> =>
    useMock
      ? (await mock()).mockRemoveEntry(appId, sessionId)
      : invoke<Session>("remove_leftover_entry", { appId, sessionId }),

  /** Look for what an uninstalled app left behind; `onProgress` fires as it searches. */
  /** `deep` also searches the whole registry and deeper folders. */
  scanLeftovers: async (
    sessionId: string,
    deep: boolean,
    onProgress: (p: ScanProgress) => void,
  ): Promise<Finding[]> => {
    if (useMock) return (await mock()).mockScan(sessionId, deep, onProgress);
    const channel = new Channel<ScanProgress>();
    channel.onmessage = onProgress;
    return invoke<Finding[]>("scan_leftovers", { sessionId, deep, onProgress: channel });
  },

  /** Start a History entry for an app that is not installed, to look for its leftovers by name. */
  scanByName: async (name: string, publisher: string | null): Promise<Session> =>
    useMock
      ? (await mock()).mockScanByName(name, publisher)
      : invoke<Session>("scan_by_name", { name, publisher }),

  /** Remove chosen leftovers by id. Risky ones must also be in `confirmed`. */
  cleanLeftovers: async (sessionId: string, ids: string[], confirmed: string[]): Promise<CleanReport> =>
    useMock
      ? (await mock()).mockClean(sessionId, ids, confirmed)
      : invoke<CleanReport>("clean_leftovers", { sessionId, ids, confirmed }),

  /** Show a leftover in File Explorer, or a key in Registry Editor. */
  revealLeftover: async (sessionId: string, id: string): Promise<void> =>
    useMock ? undefined : invoke<void>("reveal_leftover", { sessionId, id }),

  historyList: async (): Promise<HistoryEntry[]> =>
    useMock ? (await mock()).mockHistory() : invoke<HistoryEntry[]>("history_list"),

  historyUndo: async (id: string): Promise<UndoResult> =>
    useMock ? (await mock()).mockUndo(id) : invoke<UndoResult>("history_undo", { id }),

  historyReveal: async (id: string): Promise<void> => (useMock ? undefined : invoke<void>("history_reveal", { id })),

  /** Size of one entry's backups on disk. */
  historySize: async (id: string): Promise<number> =>
    useMock ? (await mock()).mockHistorySize(id) : invoke<number>("history_size", { id }),

  /** Delete one entry's backups but keep the entry (no Undo). Resolves with the bytes freed. */
  historyDiscardBackup: async (id: string): Promise<number> =>
    useMock
      ? (await mock()).mockHistoryDiscardBackup(id)
      : invoke<number>("history_discard_backup", { id }),

  /** Delete one entry and its backups for good. Resolves with the bytes freed. */
  historyDelete: async (id: string): Promise<number> =>
    useMock ? (await mock()).mockHistoryDelete(id) : invoke<number>("history_delete", { id }),

  /** Delete every entry and its backups. */
  historyClear: async (): Promise<ClearResult> =>
    useMock ? (await mock()).mockHistoryClear() : invoke<ClearResult>("history_clear"),

  getSettings: async (): Promise<Settings> =>
    useMock ? (await mock()).mockGetSettings() : invoke<Settings>("get_settings"),

  setSettings: async (value: Settings): Promise<Settings> =>
    useMock ? (await mock()).mockSetSettings(value) : invoke<Settings>("set_settings", { value }),
};
