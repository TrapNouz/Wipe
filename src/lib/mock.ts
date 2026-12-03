/**
 * Sample data for `npm run dev` in a plain browser (no Tauri backend). Never bundled
 * into release builds: ipc.ts only imports it when import.meta.env.DEV is true.
 */
import type { HistoryEntry, InstalledApp, Session, Settings, SizeUpdate, UndoResult, UninstallProgress } from "./ipc";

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
let settings: Settings = { createRestorePoint: true, dryRun: false };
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
    backup: "registry\\1.reg",
    sizeBytes: 0,
    removed: !s.dryRun,
    restored: false,
    error: null,
  });
  return structuredClone(s);
}

export async function mockHistory(): Promise<HistoryEntry[]> {
  await sleep(300);
  return sessions.map((s) => ({ ...structuredClone(s), backupBytes: s.items.length * 2048 }));
}

export async function mockUndo(id: string): Promise<UndoResult> {
  await sleep(700);
  const s = sessions.find((x) => x.id === id);
  if (!s) throw new Error("This History entry no longer exists");
  s.items.forEach((i) => (i.restored = i.removed));
  s.undoneAt = Math.floor(Date.now() / 1000);
  return { session: structuredClone(s), report: { restored: s.items.length, skippedFiles: 0, errors: [] } };
}
