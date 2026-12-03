import { create } from "zustand";

/** Short notices that slide in at the bottom right and leave by themselves. */
export type ToastTone = "info" | "success" | "error";

export interface Toast {
  id: number;
  tone: ToastTone;
  title: string;
  detail?: string;
}

/** How long a toast stays. Hovering it keeps it (see Toaster). */
export const TOAST_MS = 5000;
const MAX_TOASTS = 3;

interface ToastStore {
  toasts: Toast[];
  show: (t: Omit<Toast, "id">) => void;
  dismiss: (id: number) => void;
}

let nextId = 1;

export const useToasts = create<ToastStore>((set) => ({
  toasts: [],
  show: (t) =>
    set((s) => {
      // The same notice twice in a row is shown once.
      if (s.toasts.some((x) => x.title === t.title && x.detail === t.detail)) return s;
      return { toasts: [...s.toasts, { ...t, id: nextId++ }].slice(-MAX_TOASTS) };
    }),
  dismiss: (id) => set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })),
}));

/** Show a toast from outside React. */
export const toast = (t: Omit<Toast, "id">) => useToasts.getState().show(t);
