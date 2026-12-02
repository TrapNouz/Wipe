import { useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { ipc, type InstalledApp, type SizeUpdate } from "../../lib/ipc";

export const appsKey = ["apps"] as const;

/** Stream folder sizes into the cached list, batching updates to one render per frame. */
function measureSizes(client: QueryClient) {
  let pending = new Map<string, number>();
  let frame = 0;
  const flush = () => {
    frame = 0;
    const updates = pending;
    pending = new Map();
    client.setQueryData<InstalledApp[]>(appsKey, (apps) =>
      apps?.map((a) => (updates.has(a.id) ? { ...a, sizeBytes: updates.get(a.id) ?? a.sizeBytes } : a)),
    );
  };
  const onSize = (u: SizeUpdate) => {
    pending.set(u.id, u.sizeBytes);
    if (!frame) frame = requestAnimationFrame(flush);
  };
  ipc.measureSizes(onSize).catch((err) => console.warn("Size measuring failed", err));
}

/** Every installed app. Sizes missing from the registry fill in as they are measured. */
export function useApps() {
  const client = useQueryClient();
  return useQuery({
    queryKey: appsKey,
    queryFn: async () => {
      const apps = await ipc.listApps();
      // Start after the list is in the cache, so updates have something to patch.
      setTimeout(() => measureSizes(client), 0);
      return apps;
    },
    staleTime: Infinity,
  });
}

/** An app's icon as a data URL; `null` when it has none. Cached for the session. */
export function useAppIcon(id: string) {
  return useQuery({
    queryKey: ["app-icon", id],
    queryFn: () => ipc.appIcon(id),
    staleTime: Infinity,
    gcTime: Infinity,
  });
}
