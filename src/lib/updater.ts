import { create } from "zustand";
import type { Update } from "@tauri-apps/plugin-updater";
import { inTauri } from "./ipc";
import { toast } from "./toast";

/**
 * Wipe's own updates. The updater plugin downloads a release from GitHub and refuses to
 * install it unless its signature matches the public key built into the app, so an
 * unsigned or tampered update is never installed.
 */
export interface AvailableUpdate {
  version: string;
  currentVersion: string;
  notes: string | null;
  /** Unix milliseconds, when the release has a date. */
  date: number | null;
}

export type UpdateStatus =
  | { state: "idle" }
  | { state: "checking" }
  | { state: "upToDate"; checkedAt: number }
  | { state: "available"; update: AvailableUpdate }
  | { state: "downloading"; update: AvailableUpdate; received: number; total: number | null }
  | { state: "installing"; update: AvailableUpdate }
  | { state: "error"; message: string; update: AvailableUpdate | null };

interface UpdateStore {
  status: UpdateStatus;
  /** The sheet with release notes and Install. */
  sheetOpen: boolean;
  /** Check now. `quiet` (the background check) reports a failure with a toast only. */
  check: (options?: { quiet?: boolean }) => Promise<void>;
  /** The startup check: at most once every 24 hours, never blocking anything. */
  checkInBackground: () => Promise<void>;
  install: () => Promise<void>;
  openSheet: () => void;
  closeSheet: () => void;
}

/** The plugin's handle for the last update found; kept outside React state. */
let pending: Update | null = null;

const useMock = !inTauri && import.meta.env.DEV;
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** When the background check last ran (Unix ms), so it runs at most once a day. */
const LAST_CHECK_KEY = "wipe.lastUpdateCheck";
const CHECK_EVERY_MS = 24 * 60 * 60 * 1000;

/** The plugin's errors, in words. Anything unrecognised is shown as is. */
export function describeUpdateError(e: unknown): string {
  const raw = e instanceof Error ? e.message : String(e);
  const s = raw.toLowerCase();
  if (s.includes("signature")) return "The update isn't signed with Wipe's key, so it was not installed.";
  if (/\b(403|429)\b|rate limit/.test(s)) return "GitHub is limiting requests right now. Wipe will try again later.";
  if (/dns|network|connect|timed out|timeout|offline|unreachable|error sending request/.test(s))
    return "Wipe couldn't reach GitHub. Check your internet connection.";
  if (s.includes("valid release json") || /\b404\b/.test(s)) return "No published release was found on GitHub.";
  return raw;
}

function describe(u: Update): AvailableUpdate {
  const date = u.date ? Date.parse(u.date.replace(" ", "T").replace(/ \+00:00:00$/, "Z")) : NaN;
  return {
    version: u.version,
    currentVersion: u.currentVersion,
    notes: u.body?.trim() || null,
    date: Number.isNaN(date) ? null : date,
  };
}

const mockUpdate: AvailableUpdate = {
  version: "0.2.0",
  currentVersion: "0.1.0",
  notes: "- Leftover scanner with Safe, Likely and Risky review\n- Faster app detection\n- Fixes for long paths",
  date: Date.now() - 86_400_000,
};

export const useUpdates = create<UpdateStore>((set, get) => ({
  status: { state: "idle" },
  sheetOpen: false,

  checkInBackground: async () => {
    const last = Number(localStorage.getItem(LAST_CHECK_KEY) ?? 0);
    if (Date.now() - last < CHECK_EVERY_MS) return;
    localStorage.setItem(LAST_CHECK_KEY, String(Date.now()));
    await get().check({ quiet: true });
  },

  check: async ({ quiet = false } = {}) => {
    const busy = get().status.state;
    if (busy === "checking" || busy === "downloading" || busy === "installing") return;
    set({ status: { state: "checking" } });
    try {
      if (useMock) {
        await sleep(900);
        set({ status: { state: "available", update: mockUpdate } });
        return;
      }
      if (!inTauri) {
        set({ status: { state: "upToDate", checkedAt: Date.now() } });
        return;
      }
      const { check } = await import("@tauri-apps/plugin-updater");
      await pending?.close();
      pending = await check();
      set({
        status: pending
          ? { state: "available", update: describe(pending) }
          : { state: "upToDate", checkedAt: Date.now() },
      });
    } catch (e) {
      const message = describeUpdateError(e);
      set({ status: { state: "error", message, update: null } });
      // Settings shows the error next to Check now; the background check has no
      // place on screen, so it leaves a quiet toast.
      if (quiet) toast({ tone: "info", title: "Couldn't check for updates", detail: message });
    }
  },

  install: async () => {
    const current = get().status;
    const update = current.state === "available" || current.state === "error" ? current.update : null;
    if (!update) return;
    set({ status: { state: "downloading", update, received: 0, total: null } });
    try {
      if (useMock) {
        const total = 14_800_000;
        for (let received = 0; received < total; received += 1_300_000) {
          await sleep(120);
          set({ status: { state: "downloading", update, received, total } });
        }
        set({ status: { state: "installing", update } });
        await sleep(1500);
        set({ status: { state: "error", update, message: "The browser preview cannot install updates." } });
        return;
      }
      if (!pending) throw new Error("Check for updates again.");
      let received = 0;
      let total: number | null = null;
      // Verification happens inside downloadAndInstall: a bad or missing signature
      // rejects here and nothing is installed.
      await pending.downloadAndInstall((event) => {
        if (event.event === "Started") total = event.data.contentLength ?? null;
        if (event.event === "Progress") received += event.data.chunkLength;
        if (event.event === "Finished") {
          set({ status: { state: "installing", update } });
          return;
        }
        set({ status: { state: "downloading", update, received, total } });
      });
      // On Windows the installer usually closes Wipe itself; relaunch covers the rest.
      const { relaunch } = await import("@tauri-apps/plugin-process");
      await relaunch();
    } catch (e) {
      const message = describeUpdateError(e);
      set({ status: { state: "error", message, update } });
      if (!get().sheetOpen) toast({ tone: "error", title: `Wipe ${update.version} was not installed`, detail: message });
    }
  },

  openSheet: () => set({ sheetOpen: true }),
  closeSheet: () => {
    const s = get().status.state;
    if (s !== "downloading" && s !== "installing") set({ sheetOpen: false });
  },
}));
