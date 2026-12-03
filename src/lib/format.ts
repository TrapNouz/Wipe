const units = ["B", "KB", "MB", "GB", "TB"];

/** 1536 → "1.5 KB". Uses decimal-looking output with binary steps, like File Explorer. */
export function formatBytes(bytes: number | null | undefined): string {
  if (bytes == null) return "—";
  if (bytes < 1024) return `${bytes} B`;
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  const digits = value >= 100 ? 0 : 1;
  return `${value.toFixed(digits)} ${units[unit]}`;
}

const dateFormat = new Intl.DateTimeFormat(undefined, { dateStyle: "medium" });

/** Unix seconds → "Dec 2, 2026". */
export function formatDate(seconds: number | null | undefined): string {
  if (seconds == null) return "—";
  return dateFormat.format(new Date(seconds * 1000));
}

export function pluralize(count: number, one: string, many = `${one}s`): string {
  return `${count.toLocaleString()} ${count === 1 ? one : many}`;
}

/** "Aurora Notes'" and "Ardia's": the possessive of a name. */
export function possessive(name: string): string {
  return /s$/i.test(name.trim()) ? `${name}'` : `${name}'s`;
}

/** Stable hue from an app name, for the letter tile shown until (or instead of) an icon. */
export function hue(name: string): number {
  let h = 0;
  for (const ch of name) h = (h * 31 + ch.charCodeAt(0)) % 360;
  return h;
}
