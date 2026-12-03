import { useEffect, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { useQuery } from "@tanstack/react-query";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Sidebar } from "../components/Sidebar";
import { TitleBar } from "../components/TitleBar";
import { Toaster } from "../components/Toaster";
import { inTauri, ipc } from "../lib/ipc";
import { pageVariants } from "../lib/motion";
import { useSystemTheme } from "../lib/theme";
import { useSettings } from "../lib/settings";
import { useUpdates } from "../lib/updater";
import { UpdateSheet } from "../features/update/UpdateSheet";
import { NavigateContext } from "./navigation";
import { spring } from "../lib/motion";
import { Page } from "./pages";
import type { Route } from "./routes";

export default function App() {
  useSystemTheme();
  const [route, setRoute] = useState<Route>("all");
  const info = useQuery({ queryKey: ["system-info"], queryFn: ipc.systemInfo, enabled: inTauri });
  const { settings } = useSettings();
  const updates = useUpdates();
  const checkInBackground = useUpdates((s) => s.checkInBackground);

  // Look for a new version a few seconds after startup (at most once a day), if
  // Settings allow it and this build can verify updates. In the browser preview,
  // sample data stands in.
  const canUpdate = inTauri ? info.data?.updatesConfigured === true : import.meta.env.DEV;
  const autoCheck = settings?.checkForUpdates === true && canUpdate;
  useEffect(() => {
    if (!autoCheck) return;
    const timer = setTimeout(() => void checkInBackground(), 4000);
    return () => clearTimeout(timer);
  }, [autoCheck, checkInBackground]);
  const updateShown = ["available", "downloading", "installing"].includes(updates.status.state);

  // The window starts hidden. Show it once we know which backdrop is active,
  // so it never flashes transparent or white.
  useEffect(() => {
    if (!inTauri) {
      document.documentElement.classList.add("no-backdrop");
      return;
    }
    if (info.isPending) return;
    if (info.data?.backdrop !== "mica" && info.data?.backdrop !== "blur") {
      document.documentElement.classList.add("no-backdrop");
    }
    requestAnimationFrame(() => void getCurrentWindow().show());
  }, [info.isPending, info.data]);

  return (
    <div className="flex h-full">
      <Sidebar route={route} onNavigate={setRoute} />
      <main className="relative flex min-w-0 flex-1 flex-col border-l border-separator bg-content">
        <TitleBar>
          <AnimatePresence>
            {updateShown && (
              <motion.button
                key="update"
                type="button"
                onClick={updates.openSheet}
                initial={{ opacity: 0, scale: 0.85 }}
                animate={{ opacity: 1, scale: 1 }}
                exit={{ opacity: 0, scale: 0.85 }}
                transition={spring.bouncy}
                title="A new version of Wipe is available"
                className="rounded-full bg-accent/15 px-2.5 py-1 text-[11px] font-semibold text-accent"
              >
                Update available
              </motion.button>
            )}
            {settings?.dryRun && (
              <motion.button
                key="dry-run"
                type="button"
                onClick={() => setRoute("settings")}
                initial={{ opacity: 0, scale: 0.85 }}
                animate={{ opacity: 1, scale: 1 }}
                exit={{ opacity: 0, scale: 0.85 }}
                transition={spring.bouncy}
                title="Dry run is on: nothing will be changed. Click to open Settings."
                className="rounded-full bg-warning/15 px-2.5 py-1 text-[11px] font-semibold text-warning"
              >
                Dry run
              </motion.button>
            )}
          </AnimatePresence>
        </TitleBar>
        <div className="relative min-h-0 flex-1">
          <AnimatePresence mode="popLayout" initial={false}>
            <motion.div
              key={route}
              variants={pageVariants}
              initial="initial"
              animate="animate"
              exit="exit"
              className="absolute inset-0 overflow-y-auto"
            >
              <NavigateContext.Provider value={setRoute}>
                <Page route={route} />
              </NavigateContext.Provider>
            </motion.div>
          </AnimatePresence>
        </div>
      </main>
      <AnimatePresence>{updates.sheetOpen && <UpdateSheet key="update" />}</AnimatePresence>
      <Toaster />
    </div>
  );
}
