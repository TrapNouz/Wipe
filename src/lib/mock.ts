/**
 * Sample data for `npm run dev` in a plain browser (no Tauri backend). Never bundled
 * into release builds: ipc.ts only imports it when import.meta.env.DEV is true.
 */
import type {
  ClearResult,
  CleanReport,
  Finding,
  HistoryEntry,
  InstalledApp,
  RunningProgram,
  ScanProgress,
  Session,
  Settings,
  SizeUpdate,
  UndoResult,
  UninstallProgress,
} from "./ipc";

const names: [string, string | null, InstalledApp["source"]][] = [
  ["Aurora Notes", "Northwind Labs", "desktop"],
  ["Blueprint Studio", "Contoso", "desktop"],
  ["Cinder Browser", "Cinder Software", "desktop"],
  ["Driftwood Player", null, "portable"],
  ["Echo Mail", "Fabrikam", "store"],
  ["Fjord Photo Editor", "Fjord AS", "desktop"],
  ["Granite Terminal", "Granite", "desktop"],
  ["Harbor VPN", "Harbor Networks", "desktop"],
  ["Iris Calendar", "Fabrikam", "store"],
  ["Juniper Code", "Juniper Dev", "desktop"],
  ["Kestrel Game Launcher", "Kestrel Games", "desktop"],
  ["Lumen Reader", "Lumen", "store"],
  ["Meadow Music", "Meadow", "desktop"],
  ["Nimbus Sync", "Nimbus Cloud", "desktop"],
  ["Orbit Screenshot", null, "portable"],
  ["Pine Password Manager", "Pine Security", "desktop"],
  ["Quartz Video Converter", "Quartz", "desktop"],
  ["River Chat", "River Inc.", "desktop"],
  ["Sable Paint", "Sable", "store"],
  ["Tidal Backup", "Tidal Systems", "desktop"],
  ["Umber 3D", "Umber Foundation", "desktop"],
  ["Vale Zip", null, "portable"],
  ["Willow Weather", "Willow", "store"],
  ["Xenon Benchmark", "Xenon", "desktop"],
  ["Yarrow Recorder", "Yarrow", "desktop"],
  ["Zephyr Download Manager", "Zephyr", "desktop"],
  ["Windows Update Health Tools", "Microsoft Corporation", "desktop"],
  ["Microsoft Visual C++ 2015-2022 Redistributable (x64)", "Microsoft Corporation", "desktop"],
];

const DAY = 86_400;
const now = Math.floor(Date.now() / 1000);

export function mockListApps(): Promise<InstalledApp[]> {
  const apps = names.map(([name, publisher, source], i): InstalledApp => ({
    id: `mock:${i}`,
    name,
    publisher,
    version: `${(i % 7) + 1}.${(i * 3) % 10}.${i}`,
    installDate: now - ((i * 37) % 400) * DAY,
    // Some apps start without a size, so measuring can fill them in.
    sizeBytes: i % 4 === 0 ? null : ((i * 7919) % 6000) * 1024 * 1024,
    installLocation: `C:\\Program Files\\${name}`,
    locationInferred: false,
    source,
    isSystem: name.startsWith("Windows"),
    uninstallString: source === "desktop" ? `"C:\\Program Files\\${name}\\uninstall.exe"` : null,
    quietUninstallString: null,
    productCode: null,
    registryKeys:
      source === "desktop" ? [`HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\${name}`] : [],
    packageFullName: source === "store" ? `${name.replace(/\s/g, "")}_1.0.0.0_x64__abc` : null,
    packageFamilyName: null,
  }));
  return new Promise((resolve) => setTimeout(() => resolve(apps), 900));
}

export async function mockMeasureSizes(onSize: (u: SizeUpdate) => void): Promise<void> {
  for (let i = 0; i < names.length; i += 4) {
    await new Promise((r) => setTimeout(r, 250));
    onSize({ id: `mock:${i}`, sizeBytes: (i + 1) * 180 * 1024 * 1024 });
  }
}

// ---- Uninstall, History and Settings (kept in memory) ----

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
let settings: Settings = {
  createRestorePoint: true,
  dryRun: false,
  checkForUpdates: true,
  keepBackups: "ask",
  deepScan: false,
};
const sessions: Session[] = [];
let stop = false;

export async function mockGetSettings(): Promise<Settings> {
  return { ...settings };
}

export async function mockSetSettings(value: Settings): Promise<Settings> {
  settings = { ...value };
  return { ...settings };
}

export async function mockStopWaiting(): Promise<void> {
  stop = true;
}

/** "Driftwood Player" is open (with a background helper) until Wipe closes it. */
const openApp = `mock:${names.findIndex(([n]) => n === "Driftwood Player")}`;
let openAppClosed = false;

export async function mockAppRunning(id: string): Promise<RunningProgram[]> {
  await sleep(150);
  if (id !== openApp || openAppClosed) return [];
  const dir = "C:\\Program Files\\Driftwood Player";
  return [
    { pid: 4242, name: "Driftwood.exe", path: `${dir}\\Driftwood.exe` },
    { pid: 4243, name: "driftwood-helper.exe", path: `${dir}\\bin\\driftwood-helper.exe` },
  ];
}

export async function mockCloseApp(id: string): Promise<void> {
  await sleep(900);
  if (id === openApp) openAppClosed = true;
}

export async function mockScanByName(name: string, publisher: string | null): Promise<Session> {
  await sleep(300);
  const n = name.trim();
  if (n.length < 3) throw new Error(`"${n}" is too short or too common to search for. Type the app's full name.`);
  const match = names.find(([other]) => other.toLowerCase() === n.toLowerCase());
  if (match) throw new Error(`${match[0]} is installed. Uninstall it from Apps; Wipe then looks for its leftovers.`);
  const now = Math.floor(Date.now() / 1000);
  const s: Session = {
    id: `${n.replace(/\W+/g, "-")}-${Date.now()}`,
    appId: `name:${n.toLowerCase()}`,
    appName: n,
    publisher,
    version: null,
    source: "desktop",
    icon: null,
    installLocation: null,
    locationInferred: false,
    registryKeys: [],
    startedAt: now,
    finishedAt: now,
    dryRun: false,
    restorePoint: { status: "skipped", reason: "Nothing to uninstall" },
    uninstaller: { status: "notInstalled", command: null, exitCode: null, message: "Looked for by name" },
    items: [],
    undoneAt: null,
  };
  sessions.unshift(s);
  return structuredClone(s);
}

export async function mockUninstall(id: string, onProgress: (p: UninstallProgress) => void): Promise<Session> {
  const index = Number(id.split(":")[1] ?? 0);
  const entry = names[index] ?? names[0]!;
  const [name, publisher, source] = entry;
  stop = false;
  const s: Session = {
    id: `${name.replace(/\W+/g, "-")}-${Date.now()}`,
    appId: id,
    appName: name,
    publisher,
    version: "1.0.0",
    source,
    icon: null,
    installLocation: `C:\\Program Files\\${name}`,
    locationInferred: false,
    registryKeys: [`HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\${name}`],
    startedAt: Math.floor(Date.now() / 1000),
    finishedAt: null,
    dryRun: settings.dryRun,
    restorePoint: { status: "skipped", reason: settings.dryRun ? "Dry run" : "Turned off in Settings" },
    uninstaller: { status: "notRun", command: `"C:\\Program Files\\${name}\\uninstall.exe"`, exitCode: null, message: null },
    items: [],
    undoneAt: null,
  };
  const emit = (phase: UninstallProgress["phase"]) => onProgress({ phase, session: structuredClone(s) });
  // Portable apps: Wipe moves the folder into the backup itself, like the backend.
  if (source === "portable") {
    s.registryKeys = [];
    s.restorePoint = { status: "skipped", reason: "Wipe keeps a backup of the folder instead" };
    s.uninstaller = { status: "notRun", command: `Remove the folder ${s.installLocation}`, exitCode: null, message: null };
    emit("uninstalling");
    await sleep(900);
    emit("verifying");
    await sleep(400);
    const removed = !settings.dryRun;
    if (removed) {
      s.items.push({
        kind: "folder",
        target: s.installLocation ?? "",
        label: null,
        backup: settings.keepBackups === "never" ? null : "files\\1.folder",
        sizeBytes: 1_240_000_000,
        removed: true,
        restored: false,
        error: null,
      });
    }
    s.uninstaller = { ...s.uninstaller, status: removed ? "removed" : "dryRun" };
    s.finishedAt = Math.floor(Date.now() / 1000);
    sessions.unshift(s);
    emit("done");
    return structuredClone(s);
  }
  if (settings.createRestorePoint && !settings.dryRun) {
    emit("restorePoint");
    await sleep(1100);
    s.restorePoint = { status: "created", sequence: 42 };
  }
  emit("uninstalling");
  for (let t = 0; t < 26 && !stop; t++) await sleep(100);
  emit("verifying");
  await sleep(700);
  const outcome = settings.dryRun ? "dryRun" : stop ? "stillInstalled" : (["removed", "removed", "entryLeftBehind", "removed", "stillInstalled"] as const)[index % 5]!;
  s.uninstaller = {
    ...s.uninstaller,
    status: outcome,
    exitCode: outcome === "dryRun" ? null : 0,
    message:
      outcome === "entryLeftBehind"
        ? "The app's folder is gone, but its entry is still listed."
        : outcome === "stillInstalled"
          ? stop
            ? "Wipe stopped waiting. The uninstaller may still be open."
            : "The app is still installed. The uninstaller may have been cancelled."
          : null,
  };
  s.finishedAt = Math.floor(Date.now() / 1000);
  sessions.unshift(s);
  emit("done");
  return structuredClone(s);
}

export async function mockRecheck(sessionId: string): Promise<Session> {
  await sleep(500);
  const s = sessions.find((x) => x.id === sessionId);
  if (!s) throw new Error("This History entry no longer exists");
  return structuredClone(s);
}

export async function mockRemoveEntry(_appId: string, sessionId: string | null): Promise<Session> {
  await sleep(600);
  const s = sessions.find((x) => x.id === sessionId);
  if (!s) throw new Error("This History entry no longer exists");
  s.items.push({
    kind: "registryKey",
    target: s.registryKeys[0] ?? "",
    label: null,
    backup: "registry\\1.reg",
    sizeBytes: 0,
    removed: !s.dryRun,
    restored: false,
    error: null,
  });
  return structuredClone(s);
}

/** Backups are compressed: about a third of what was removed. */
const backupBytes = (s: Session) => {
  const backed = s.items.filter((i) => i.backup);
  return backed.length ? Math.round(backed.reduce((sum, i) => sum + i.sizeBytes, 0) * 0.32) + 2048 : 0;
};

export async function mockHistory(): Promise<HistoryEntry[]> {
  await sleep(300);
  return sessions.map((s) => ({ ...structuredClone(s), backupBytes: backupBytes(s) }));
}

export async function mockHistorySize(id: string): Promise<number> {
  const s = sessions.find((x) => x.id === id);
  if (!s) throw new Error("This History entry no longer exists");
  return backupBytes(s);
}

export async function mockHistoryDiscardBackup(id: string): Promise<number> {
  await sleep(250);
  const s = sessions.find((x) => x.id === id);
  if (!s) throw new Error("This History entry no longer exists");
  const bytes = backupBytes(s);
  for (const item of s.items) item.backup = null;
  return bytes;
}

export async function mockHistoryDelete(id: string): Promise<number> {
  await sleep(250);
  const i = sessions.findIndex((x) => x.id === id);
  if (i < 0) throw new Error("This History entry no longer exists");
  const bytes = backupBytes(sessions[i]!);
  sessions.splice(i, 1);
  return bytes;
}

export async function mockHistoryClear(): Promise<ClearResult> {
  await sleep(400);
  const freedBytes = sessions.reduce((sum, s) => sum + backupBytes(s), 0);
  const deleted = sessions.splice(0).length;
  return { deleted, freedBytes, errors: [] };
}

export async function mockUndo(id: string): Promise<UndoResult> {
  await sleep(700);
  const s = sessions.find((x) => x.id === id);
  if (!s) throw new Error("This History entry no longer exists");
  let restored = 0;
  let notBackedUp = 0;
  for (const i of s.items) {
    if (!i.removed || i.restored) continue;
    if (i.backup === null) {
      notBackedUp++;
      continue;
    }
    i.restored = true;
    restored++;
  }
  s.undoneAt = Math.floor(Date.now() / 1000);
  return { session: structuredClone(s), report: { restored, skippedFiles: 0, notBackedUp, errors: [] } };
}

const scans = new Map<string, Finding[]>();
const possessive = (name: string) => (name.endsWith("s") ? `${name}'` : `${name}'s`);

/** A plausible set of leftovers: each tier, one in Documents, and a large folder. */
export async function mockScan(
  sessionId: string,
  deep: boolean,
  onProgress: (p: ScanProgress) => void,
): Promise<Finding[]> {
  // Roughly what a real scan reports: areas in order, counters ticking up.
  const areas: [string, number, number][] = [
    ["Install folder", 1, 1],
    ["Program Files", 140, 1],
    ["Program Files (x86)", 90, 0],
    ["ProgramData", 60, 1],
    ["AppData\\Roaming", 120, 1],
    ["AppData\\Local", 210, 1],
    ["Documents", 40, 1],
    ["Registry", 900, 2],
    ["Installed apps", 1, 0],
    ["Shortcuts", 80, 1],
    ["Startup", 30, 1],
    ["App Paths", 400, 0],
    ["Windows records", 2_400, 1],
    ["Components", 14_000, 0],
    ["File types", 6_000, 0],
    ["Firewall", 600, 1],
    ["Windows Installer", 300, 0],
    ["Services", 700, 1],
    ["Scheduled tasks", 180, 1],
    ...(deep ? ([["Whole registry", 380_000, 1]] as [string, number, number][]) : []),
    ["Safety check", 0, 0],
  ];
  let checked = 0;
  let found = 0;
  for (const [area, count, hits] of areas) {
    for (let step = 0; step < 4; step++) {
      checked += Math.round(count / 4);
      if (step === 3) found += hits;
      onProgress({ area, checked, found });
      await sleep(70);
    }
  }
  const s = sessions.find((x) => x.id === sessionId);
  if (!s) throw new Error("This History entry no longer exists");
  const app = s.appName;
  const pub = s.publisher ?? "its publisher";
  const user = "C:\\Users\\Alex";
  const rows: Omit<Finding, "id" | "needsAdmin" | "label">[] = [
    {
      kind: "folder",
      target: `C:\\Program Files\\${app}`,
      tier: "safe",
      reason: `The folder ${app} was installed in`,
      sizeBytes: 48_200_000,
      userData: false,
    },
    {
      kind: "registryKey",
      target: `HKCU\\SOFTWARE\\${pub}\\${app}`,
      tier: "safe",
      reason: `${possessive(app)} settings key under ${pub}`,
      sizeBytes: 0,
      userData: false,
    },
    {
      kind: "shortcut",
      target: `${user}\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs\\${app}.lnk`,
      tier: "safe",
      reason: "Shortcut to a file that no longer exists",
      sizeBytes: 2_100,
      userData: false,
    },
    {
      kind: "folder",
      target: `${user}\\AppData\\Roaming\\${app}`,
      tier: "likely",
      reason: `Named after ${app}, in AppData\\Roaming`,
      sizeBytes: 3_400_000,
      userData: false,
    },
    {
      kind: "folder",
      target: `${user}\\AppData\\Local\\${app}\\Cache`,
      tier: "likely",
      reason: `Named after ${app}, in AppData\\Local`,
      sizeBytes: app.length % 2 ? 2_600_000_000 : 412_000_000,
      userData: false,
    },
    {
      kind: "registryKey",
      target: `HKLM\\SOFTWARE\\WOW6432Node\\${app}`,
      tier: "likely",
      reason: `Settings key named after ${app}`,
      sizeBytes: 0,
      userData: false,
    },
    {
      kind: "folder",
      target: `${user}\\Documents\\${app}`,
      tier: "risky",
      reason: `Named after ${app}, in Documents`,
      sizeBytes: 12_500_000,
      userData: true,
    },
    {
      kind: "folder",
      target: `${user}\\AppData\\Local\\${pub}`,
      tier: "risky",
      reason: `${possessive(pub)} folder in AppData\\Local. Nothing else from them is installed`,
      sizeBytes: 900_000,
      userData: false,
    },
  ];
  const exe = `C:\\Program Files\\${app}\\${app.replace(/\s+/g, "")}.exe`;
  const extra: Omit<Finding, "id" | "needsAdmin">[] = [
    {
      kind: "registryValue",
      target: "HKCU\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run",
      label: `${app} Helper`,
      tier: "safe",
      reason: `Starts a program from ${possessive(app)} folder when you sign in`,
      sizeBytes: 0,
      userData: false,
    },
    {
      kind: "registryValue",
      target: "HKCU\\SOFTWARE\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\Shell\\MuiCache",
      label: `${exe}.FriendlyAppName`,
      tier: "safe",
      reason: "Windows' cached name of the app's program",
      sizeBytes: 0,
      userData: false,
    },
    {
      kind: "service",
      target: `${app.replace(/\s+/g, "")}Update`,
      label: `${app} Update Service`,
      tier: "safe",
      reason: `Service that runs a program from ${possessive(app)} folder`,
      sizeBytes: 0,
      userData: false,
    },
    {
      kind: "task",
      target: `\\${pub}\\${app} Updater`,
      label: `${app} Updater`,
      tier: "safe",
      reason: `Scheduled task that runs a program from ${possessive(app)} folder`,
      sizeBytes: 0,
      userData: false,
    },
    {
      kind: "registryKey",
      target: `HKLM\\SYSTEM\\CurrentControlSet\\Services\\EventLog\\Application\\${app}`,
      label: null,
      tier: "safe",
      reason: `Lets Windows show ${possessive(app)} messages in the Application event log`,
      sizeBytes: 0,
      userData: false,
    },
    {
      kind: "firewallRule",
      target: "{5C3E1A2B-7F44-4D8E-9A61-0B2C3D4E5F60}",
      label: app,
      tier: "safe",
      reason: `Firewall rule for a program in ${possessive(app)} folder`,
      sizeBytes: 0,
      userData: false,
    },
    ...(deep
      ? [
          {
            kind: "registryValue" as const,
            target: "HKCU\\SOFTWARE\\SomeEditor\\Recent",
            label: "File1",
            tier: "risky" as const,
            reason: `Points to ${possessive(app)} folder`,
            sizeBytes: 0,
            userData: false,
          },
        ]
      : []),
  ];
  // The browser preview acts like Wipe without administrator rights: HKLM, services,
  // scheduled tasks and firewall rules are off limits.
  const findings = [...rows.map((r) => ({ ...r, label: null })), ...extra].map((r, i) => ({
    ...r,
    needsAdmin: r.target.startsWith("HKLM") || r.kind === "service" || r.kind === "task" || r.kind === "firewallRule",
    id: `f${i + 1}`,
  }));
  scans.set(sessionId, findings);
  return findings;
}

export async function mockClean(sessionId: string, ids: string[], confirmed: string[]): Promise<CleanReport> {
  const s = sessions.find((x) => x.id === sessionId);
  const findings = scans.get(sessionId);
  if (!s || !findings) throw new Error("Scan again: Wipe no longer has this list of leftovers");
  await sleep(500 + ids.length * 220);
  let removed = 0;
  let alreadyGone = 0;
  let freedBytes = 0;
  const notRemoved: CleanReport["notRemoved"] = [];
  for (const f of findings.filter((x) => ids.includes(x.id))) {
    if (f.tier === "risky" && !confirmed.includes(f.id)) {
      notRemoved.push({ target: f.target, kind: f.kind, reason: "Risky items need your confirmation" });
    } else if (f.kind === "shortcut" && s.appName.length % 3 === 0) {
      alreadyGone++;
    } else if (f.target.endsWith("Cache")) {
      notRemoved.push({ target: f.target, kind: f.kind, reason: "In use by a running program (cache.db)" });
    } else {
      removed++;
      freedBytes += f.sizeBytes;
      s.items.push({
        kind: f.kind === "shortcut" ? "file" : f.kind,
        target: f.kind === "registryValue" ? `${f.target}\\${f.label}` : f.target,
        label: f.label,
        backup: s.dryRun || settings.keepBackups === "never" ? null : `files\\${s.items.length + 1}.zip`,
        sizeBytes: f.sizeBytes,
        removed: !s.dryRun,
        restored: false,
        error: null,
      });
    }
  }
  scans.delete(sessionId);
  return { session: structuredClone(s), removed, alreadyGone, freedBytes, notRemoved };
}
