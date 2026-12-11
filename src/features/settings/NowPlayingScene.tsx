import { useId } from "react";
import { cn } from "@/lib/cn";

/**
 * Card: Kyrie. The calm mock game the now playing previews sit on: a dusky sky with a soft glow,
 * layered hills, and a quiet game HUD (crosshair, health, abilities, ammo). It only dresses the
 * Settings previews: the overlay image itself comes from the same renderer as the screen and the
 * recording, and nothing here reaches a clip. Fixed picture colours, not theme colours, so every
 * theme shows the same scene. `top` keeps the sky in view for the short style thumbnails.
 */
export function NowPlayingScene({ className, top, hud = true }: { className?: string; top?: boolean; hud?: boolean }) {
  const id = useId().replace(/:/g, "");
  const sky = `${id}-sky`;
  const glow = `${id}-glow`;
  const haze = `${id}-haze`;
  const shade = `${id}-shade`;
  return (
    <svg
      aria-hidden="true"
      focusable="false"
      viewBox="0 0 1280 720"
      preserveAspectRatio={top ? "xMidYMin slice" : "xMidYMid slice"}
      className={cn("pointer-events-none absolute inset-0 size-full", className)}
    >
      <defs>
        <linearGradient id={sky} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#1a2436" />
          <stop offset="0.55" stopColor="#2c3550" />
          <stop offset="1" stopColor="#3b3a52" />
        </linearGradient>
        <radialGradient id={glow} cx="0.74" cy="0.3" r="0.42">
          <stop offset="0" stopColor="#f0b98a" stopOpacity="0.5" />
          <stop offset="0.45" stopColor="#c58d86" stopOpacity="0.16" />
          <stop offset="1" stopColor="#c58d86" stopOpacity="0" />
        </radialGradient>
        <linearGradient id={haze} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#8fa3c4" stopOpacity="0" />
          <stop offset="1" stopColor="#8fa3c4" stopOpacity="0.14" />
        </linearGradient>
        <radialGradient id={shade} cx="0.5" cy="0.45" r="0.75">
          <stop offset="0.6" stopColor="#05070b" stopOpacity="0" />
          <stop offset="1" stopColor="#05070b" stopOpacity="0.5" />
        </radialGradient>
      </defs>
      <rect width="1280" height="720" fill={`url(#${sky})`} />
      <rect width="1280" height="720" fill={`url(#${glow})`} />
      <circle cx="948" cy="214" r="34" fill="#f6d2ad" opacity="0.55" />
      {/* Hills, far to near. */}
      <path d="M0 430 C150 380 260 400 380 372 C520 340 610 392 760 360 C900 330 1010 372 1130 350 C1200 338 1250 344 1280 348 V720 H0 Z" fill="#3a4561" />
      <rect y="330" width="1280" height="120" fill={`url(#${haze})`} />
      <path d="M0 500 C120 460 240 470 360 446 C470 424 560 468 700 452 C860 434 960 470 1090 448 C1180 432 1240 440 1280 444 V720 H0 Z" fill="#283149" />
      <path d="M180 470 l14 -64 h10 l4 -26 h12 l4 26 h10 l14 64 z" fill="#232b40" />
      <path d="M0 580 C160 548 300 560 460 540 C620 520 760 566 940 548 C1080 534 1190 552 1280 546 V720 H0 Z" fill="#1a2133" />
      <path d="M0 660 C220 630 420 646 640 628 C860 610 1060 640 1280 624 V720 H0 Z" fill="#11161f" />
      <rect width="1280" height="720" fill={`url(#${shade})`} />
      {hud && (
        <g>
          {/* Crosshair. */}
          <g stroke="#ffffff" strokeOpacity="0.7" strokeWidth="3" strokeLinecap="round">
            <path d="M640 346 v-12 M640 374 v12 M626 360 h-12 M654 360 h12" />
          </g>
          {/* Health. */}
          <rect x="40" y="652" width="232" height="14" rx="7" fill="#000000" fillOpacity="0.4" />
          <rect x="40" y="652" width="168" height="14" rx="7" fill="#7fd1a8" fillOpacity="0.85" />
          <rect x="40" y="628" width="64" height="12" rx="6" fill="#ffffff" fillOpacity="0.28" />
          {/* Abilities. */}
          {[0, 1, 2, 3].map((i) => (
            <rect key={i} x={560 + i * 44} y="636" width="32" height="32" rx="9" fill="#000000" fillOpacity="0.38" stroke="#ffffff" strokeOpacity={i === 1 ? 0.6 : 0.18} strokeWidth="2" />
          ))}
          {/* Ammo. */}
          {Array.from({ length: 10 }, (_, i) => (
            <rect key={i} x={1096 + i * 15} y="640" width="8" height="26" rx="3" fill="#ffffff" fillOpacity={i < 7 ? 0.7 : 0.2} />
          ))}
        </g>
      )}
    </svg>
  );
}
