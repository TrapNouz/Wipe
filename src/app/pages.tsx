import type { Route } from "./routes";
import { PageHeader } from "../components/PageHeader";
import { EmptyState } from "../components/EmptyState";
import { GridIcon, HistoryIcon } from "../components/icons";
import { SettingsPage } from "../features/settings/SettingsPage";
import { AppsPage } from "../features/apps/AppsPage";

/** Placeholder pages until the features land in later stages. */
export function Page({ route }: { route: Route }) {
  switch (route) {
    case "all":
    case "recent":
    case "large":
    case "store":
      return <AppsPage preset={route} />;
    case "history":
      return (
        <Placeholder title="History" icon={HistoryIcon} message="Every uninstall Wipe performs, with a backup you can restore." />
      );
    case "settings":
      return <SettingsPage />;
  }
}

function Placeholder({ title, icon, message }: { title: string; icon: typeof GridIcon; message: string }) {
  return (
    <div className="flex h-full flex-col">
      <PageHeader title={title} />
      <EmptyState icon={icon} title="Coming soon" message={message} />
    </div>
  );
}
