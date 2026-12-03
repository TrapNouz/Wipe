import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ipc, type Settings } from "./ipc";

const settingsKey = ["settings"] as const;

/** Settings live in the backend; this reads them and saves changes optimistically. */
export function useSettings() {
  const client = useQueryClient();
  const query = useQuery({ queryKey: settingsKey, queryFn: ipc.getSettings, staleTime: Infinity });
  const mutation = useMutation({
    mutationFn: ipc.setSettings,
    onMutate: async (next: Settings) => {
      await client.cancelQueries({ queryKey: settingsKey });
      const previous = client.getQueryData<Settings>(settingsKey);
      client.setQueryData(settingsKey, next);
      return { previous };
    },
    onError: (_err, _next, context) => client.setQueryData(settingsKey, context?.previous),
    onSuccess: (saved) => client.setQueryData(settingsKey, saved),
  });

  const update = (patch: Partial<Settings>) => {
    if (query.data) mutation.mutate({ ...query.data, ...patch });
  };
  return { settings: query.data, update, error: mutation.error };
}
