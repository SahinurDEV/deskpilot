/** The DeskPilot mark: a dark pointer on a sky blue tile. */
export function Mark({ size = 28 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 64 64" aria-hidden="true">
      <defs>
        <linearGradient id="mark-sky" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor="#A0D8FF" />
          <stop offset="1" stopColor="#2F9BFF" />
        </linearGradient>
      </defs>
      <rect x="2" y="2" width="60" height="60" rx="16" fill="url(#mark-sky)" />
      <rect x="3" y="3" width="58" height="58" rx="15" fill="none" stroke="#fff" strokeOpacity=".55" strokeWidth="1.5" />
      <path d="M21 19 46 29.5 35 35 29.5 46.500Z" fill="#0B0D12" stroke="#0B0D12" strokeWidth="5" strokeLinejoin="round" />
    </svg>
  );
}

/** The AI's own pointer. */
export function Pointer({ size = 30 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 40 40" aria-hidden="true" className="ptr-svg">
      <path d="M9 7 31 16.5 21 21.5 16 32Z" fill="#0B0D12" stroke="#fff" strokeWidth="5.5" strokeLinejoin="round" />
      <path d="M9 7 31 16.5 21 21.5 16 32Z" fill="#0B0D12" stroke="#0B0D12" strokeWidth="2.5" strokeLinejoin="round" />
    </svg>
  );
}

export function Mic() {
  return (
    <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" aria-hidden="true">
      <rect x="9" y="3" width="6" height="11" rx="3" />
      <path d="M5.5 11.500a6.5 6.5 0 0 0 13 0M12 18v3" />
    </svg>
  );
}

export function Wave({ bars = [6, 13, 18, 11, 6] }: { bars?: number[] }) {
  return (
    <span className="wave" aria-hidden="true">
      {bars.map((h, i) => (
        <i key={i} style={{ height: h, animationDelay: `${i * 0.12}s` }} />
      ))}
    </span>
  );
}
