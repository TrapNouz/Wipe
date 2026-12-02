import { useState } from "react";
import { motion } from "framer-motion";
import type { InstalledApp } from "../../lib/ipc";
import { spring } from "../../lib/motion";
import { useAppIcon } from "./useApps";

/** Stable hue from the app name, for the letter tile shown until (or instead of) an icon. */
function hue(name: string): number {
  let h = 0;
  for (const ch of name) h = (h * 31 + ch.charCodeAt(0)) % 360;
  return h;
}

/**
 * App icon with a letter-tile placeholder that cross-fades to the real icon.
 * Pass `layoutId` to make it a shared element between the list row and the detail panel.
 */
export function AppIcon({ app, size, layoutId }: { app: InstalledApp; size: number; layoutId?: string }) {
  const icon = useAppIcon(app.id);
  const [loaded, setLoaded] = useState(false);
  const h = hue(app.name);
  const letter = app.name.trim().charAt(0).toUpperCase() || "?";

  return (
    <motion.div
      layoutId={layoutId}
      transition={spring.smooth}
      className="relative shrink-0"
      style={{ width: size, height: size }}
    >
      <motion.div
        initial={false}
        animate={{ opacity: loaded ? 0 : 1 }}
        transition={spring.smooth}
        className="absolute inset-0 flex items-center justify-center rounded-[24%] font-semibold text-white"
        style={{
          fontSize: size * 0.42,
          background: `linear-gradient(145deg, hsl(${h} 70% 62%), hsl(${(h + 30) % 360} 65% 48%))`,
        }}
      >
        {letter}
      </motion.div>
      {icon.data && (
        <motion.img
          src={icon.data}
          alt=""
          draggable={false}
          onLoad={() => setLoaded(true)}
          initial={{ opacity: 0, scale: 0.9 }}
          animate={{ opacity: loaded ? 1 : 0, scale: loaded ? 1 : 0.9 }}
          transition={spring.smooth}
          className="absolute inset-0 size-full object-contain"
        />
      )}
    </motion.div>
  );
}
