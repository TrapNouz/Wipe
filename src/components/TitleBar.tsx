import { useEffect, useState, type ReactNode } from "react";
import { motion } from "framer-motion";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { inTauri } from "../lib/ipc";
import { spring } from "../lib/motion";
import { CloseGlyph, MaximizeGlyph, MinimizeGlyph, RestoreGlyph } from "./icons";

const appWindow = inTauri ? getCurrentWindow() : null;

/** Draggable toolbar strip with Windows caption buttons on the right. */
export function TitleBar({ children }: { children?: ReactNode }) {
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    if (!appWindow) return;
    let unlisten: (() => void) | undefined;
    const sync = () => void appWindow.isMaximized().then(setMaximized);
    sync();
    void appWindow.onResized(sync).then((fn) => (unlisten = fn));
    return () => unlisten?.();
  }, []);

  return (
    <div data-tauri-drag-region className="flex h-12 shrink-0 items-center pl-6">
      <div data-tauri-drag-region className="flex min-w-0 flex-1 items-center gap-3">
        {children}
      </div>
      {appWindow && (
        <div className="flex h-full self-start">
          <CaptionButton label="Minimize" onClick={() => void appWindow.minimize()}>
            <MinimizeGlyph />
          </CaptionButton>
          <CaptionButton label={maximized ? "Restore" : "Maximize"} onClick={() => void appWindow.toggleMaximize()}>
            {maximized ? <RestoreGlyph /> : <MaximizeGlyph />}
          </CaptionButton>
          <CaptionButton label="Close" danger onClick={() => void appWindow.close()}>
            <CloseGlyph />
          </CaptionButton>
        </div>
      )}
    </div>
  );
}

function CaptionButton({
  label,
  danger,
  onClick,
  children,
}: {
  label: string;
  danger?: boolean;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <motion.button
      type="button"
      aria-label={label}
      title={label}
      onClick={onClick}
      whileTap={{ scale: 0.9 }}
      transition={spring.snappy}
      className={`flex h-9 w-[46px] items-center justify-center text-label-2 transition-colors duration-150 ${
        danger ? "hover:bg-[#c42b1c] hover:text-white" : "hover:bg-fill-2 hover:text-label"
      }`}
    >
      {children}
    </motion.button>
  );
}
