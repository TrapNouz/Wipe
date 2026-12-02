/**
 * Sample data for `npm run dev` in a plain browser (no Tauri backend). Never bundled
 * into release builds: ipc.ts only imports it when import.meta.env.DEV is true.
 */
import type { InstalledApp, SizeUpdate } from "./ipc";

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
