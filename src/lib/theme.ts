import { useEffect } from "react";

const darkQuery = "(prefers-color-scheme: dark)";
const reducedMotionQuery = "(prefers-reduced-motion: reduce)";

export function applyTheme(dark: boolean) {
  document.documentElement.dataset.theme = dark ? "dark" : "light";
}

/** Set the theme before first paint so the window never flashes the wrong colors. */
export function initTheme() {
  applyTheme(window.matchMedia(darkQuery).matches);
}

/** Follow the system light/dark setting, cross-fading the window when it changes. */
export function useSystemTheme() {
  useEffect(() => {
    const media = window.matchMedia(darkQuery);
    const onChange = (event: MediaQueryListEvent) => {
      const reduce = window.matchMedia(reducedMotionQuery).matches;
      if (!reduce && typeof document.startViewTransition === "function") {
        document.startViewTransition(() => applyTheme(event.matches));
      } else {
        applyTheme(event.matches);
      }
    };
    media.addEventListener("change", onChange);
    return () => media.removeEventListener("change", onChange);
  }, []);
}
