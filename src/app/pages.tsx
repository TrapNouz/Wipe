import type { Route } from "./routes";
import { PageHeader } from "../components/PageHeader";
import { EmptyState } from "../components/EmptyState";
import { BagIcon, ClockIcon, DiskIcon, GridIcon, HistoryIcon } from "../components/icons";
import { SettingsPage } from "../features/settings/SettingsPage";

/** Placeholder pages until the features land in later stages. */
export function Page({ route }: { route: Route }) {
  switch (route) {
    case "all":
      return (
        <Placeholder title="All Apps" icon={GridIcon} message="Every desktop, Store and portable app on this PC will appear here." />
      );
    case "recent":
      return (
        <Placeholder title="Recently Installed" icon={ClockIcon} message="Apps installed in the last 30 days." />
      );
    case "large":
      return <Placeholder title="Large Apps" icon={DiskIcon} message="Apps that take up the most space." />;
    case "store":
      return <Placeholder title="Store Apps" icon={BagIcon} message="Apps installed from the Microsoft Store." />;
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
