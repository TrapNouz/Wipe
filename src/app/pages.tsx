import type { Route } from "./routes";
import { SettingsPage } from "../features/settings/SettingsPage";
import { AppsPage } from "../features/apps/AppsPage";
import { HistoryPage } from "../features/history/HistoryPage";

export function Page({ route }: { route: Route }) {
  switch (route) {
    case "all":
    case "recent":
    case "large":
    case "store":
      return <AppsPage preset={route} />;
    case "history":
      return <HistoryPage />;
    case "settings":
      return <SettingsPage />;
  }
}
