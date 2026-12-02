import { Channel, invoke, isTauri } from "@tauri-apps/api/core";

export const inTauri = isTauri();

/** Mirrors `system::SystemInfo` in src-tauri/src/system.rs. */
export interface SystemInfo {
  version: string;
  isElevated: boolean;
  osBuild: number;
  backdrop: "mica" | "blur" | "none";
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
};
