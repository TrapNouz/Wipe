import { motion } from "framer-motion";
import { navSections, type Route } from "../app/routes";
import { spring } from "../lib/motion";
import { WipeMark } from "./icons";

interface SidebarProps {
  route: Route;
  onNavigate: (route: Route) => void;
}

/** Translucent sidebar: the native Mica backdrop shows through it. */
export function Sidebar({ route, onNavigate }: SidebarProps) {
  return (
    <aside className="flex w-[232px] shrink-0 flex-col bg-(--sidebar)">
      <div data-tauri-drag-region className="flex h-12 items-center gap-2.5 px-5">
        <WipeMark />
        <span data-tauri-drag-region className="text-[15px] font-semibold tracking-[-0.02em]">
          Wipe
        </span>
      </div>

      <nav className="flex flex-col gap-5 px-3 pt-3" aria-label="Main">
        {navSections.map((section) => (
          <div key={section.title} className="flex flex-col gap-0.5">
            <div className="px-3 pb-1 text-[11px] font-semibold tracking-[0.02em] text-label-3">
              {section.title}
            </div>
            {section.items.map((item) => {
              const active = item.route === route;
              const Icon = item.icon;
              return (
                <motion.button
                  key={item.route}
                  type="button"
                  onClick={() => onNavigate(item.route)}
                  aria-current={active ? "page" : undefined}
                  whileTap={{ scale: 0.97 }}
                  transition={spring.snappy}
                  className="relative flex h-8 items-center gap-2.5 rounded-[9px] px-3 text-left text-[13px] font-medium outline-none"
                >
                  {active && (
                    <motion.span
                      layoutId="sidebar-active"
                      transition={spring.smooth}
                      className="absolute inset-0 rounded-[9px] bg-fill-2"
                    />
                  )}
                  <span className={`relative ${active ? "text-accent" : "text-label-2"}`}>
                    <Icon size={17} />
                  </span>
                  <span className="relative">{item.label}</span>
                </motion.button>
              );
            })}
          </div>
        ))}
      </nav>
    </aside>
  );
}
