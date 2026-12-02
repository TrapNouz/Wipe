import { invoke, isTauri } from "@tauri-apps/api/core";

/** Mirrors `system::SystemInfo` in src-tauri/src/system.rs. */
export interface SystemInfo {
  version: string;
  isElevated: boolean;
  osBuild: number;
  backdrop: "mica" | "blur" | "none";
}

/** Typed wrappers around the Rust commands. All backend calls go through here. */
export const ipc = {
  systemInfo: () => invoke<SystemInfo>("system_info"),
};

export const inTauri = isTauri();
