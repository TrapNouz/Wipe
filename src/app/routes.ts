import type { ComponentType } from "react";
import { BagIcon, ClockIcon, DiskIcon, GearIcon, GridIcon, HistoryIcon } from "../components/icons";

export type Route = "all" | "recent" | "large" | "store" | "history" | "settings";

export interface NavItem {
  route: Route;
  label: string;
  icon: ComponentType<{ size?: number }>;
}

export const navSections: { title: string; items: NavItem[] }[] = [
  {
    title: "Library",
    items: [
      { route: "all", label: "All Apps", icon: GridIcon },
      { route: "recent", label: "Recently Installed", icon: ClockIcon },
      { route: "large", label: "Large Apps", icon: DiskIcon },
      { route: "store", label: "Store Apps", icon: BagIcon },
    ],
  },
  {
    title: "Wipe",
    items: [
      { route: "history", label: "History", icon: HistoryIcon },
      { route: "settings", label: "Settings", icon: GearIcon },
    ],
  },
];
