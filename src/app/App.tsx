import { useEffect, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { useQuery } from "@tanstack/react-query";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Sidebar } from "../components/Sidebar";
import { TitleBar } from "../components/TitleBar";
import { inTauri, ipc } from "../lib/ipc";
import { pageVariants } from "../lib/motion";
import { useSystemTheme } from "../lib/theme";
import { Page } from "./pages";
import type { Route } from "./routes";

export default function App() {
  useSystemTheme();
  const [route, setRoute] = useState<Route>("all");
  const info = useQuery({ queryKey: ["system-info"], queryFn: ipc.systemInfo, enabled: inTauri });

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
        <TitleBar />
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
              <Page route={route} />
            </motion.div>
          </AnimatePresence>
        </div>
      </main>
    </div>
  );
}
