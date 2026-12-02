/** Placeholder rows shown while apps load. No spinners on lists. */
export function SkeletonRows({ count = 10 }: { count?: number }) {
  return (
    <div className="flex flex-col px-4" aria-busy="true" aria-label="Loading apps">
      {Array.from({ length: count }, (_, i) => (
        <div key={i} className="flex h-[60px] items-center gap-3 px-3" style={{ opacity: 1 - i * 0.08 }}>
          <div className="shimmer size-10 shrink-0 rounded-[10px] bg-fill" />
          <div className="flex flex-1 flex-col gap-2">
            <div className="shimmer h-3 rounded bg-fill" style={{ width: `${30 + ((i * 17) % 35)}%` }} />
            <div className="shimmer h-2.5 w-1/5 rounded bg-fill" />
          </div>
          <div className="shimmer h-3 w-14 rounded bg-fill" />
        </div>
      ))}
    </div>
  );
}
