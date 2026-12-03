import { hue } from "../../lib/format";

/** An app's icon as History saved it, or its first letter on a colour from its name. */
export function SessionIcon({ name, icon, size = 40 }: { name: string; icon: string | null; size?: number }) {
  if (icon)
    return (
      <img src={icon} alt="" draggable={false} className="shrink-0 object-contain" style={{ width: size, height: size }} />
    );
  const h = hue(name);
  return (
    <span
      className="flex shrink-0 items-center justify-center rounded-[24%] font-semibold text-white"
      style={{
        width: size,
        height: size,
        fontSize: Math.round(size * 0.42),
        background: `linear-gradient(145deg, hsl(${h} 70% 62%), hsl(${(h + 30) % 360} 65% 48%))`,
      }}
    >
      {name.trim().charAt(0).toUpperCase() || "?"}
    </span>
  );
}
