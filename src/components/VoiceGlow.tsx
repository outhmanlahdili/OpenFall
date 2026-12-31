import { type ReactNode, useEffect, useRef } from "react";

const DEFAULT_COLORS = [
  "#FF4D6D",
  "#FF9F1C",
  "#FFD60A",
  "#3DDC97",
  "#22B8FF",
  "#7B61FF",
  "#F15BB5",
];

const LOBE_COUNT = 7;

export interface VoiceGlowProps {
  /** Audio/activity level in 0..1, or a per-frame getter for 60fps updates without re-renders. */
  level?: number | (() => number);
  /** Gathers lobes into a tighter spectrum beam that sweeps side-to-side. */
  processing?: boolean;
  /** Fades the glow overlay in/out smoothly. */
  active?: boolean;
  /** Freezes lobe transforms in place. */
  paused?: boolean;
  /** Up to 7 lobe colors distributed left-to-right. */
  colors?: string[];
  sensitivity?: number;
  threshold?: number;
  attack?: number;
  release?: number;
  reach?: number;
  spread?: number;
  flow?: number;
  bend?: number;
  idle?: number;
  strength?: number;
  blur?: number;
  className?: string;
  "data-expanded"?: boolean;
  children: ReactNode;
}

function clamp(v: number, min: number, max: number): number {
  return v < min ? min : v > max ? max : v;
}

function buildPalette(colors?: string[]): string[] {
  const source = colors && colors.length > 0 ? colors : DEFAULT_COLORS;
  return Array.from({ length: LOBE_COUNT }, (_, i) => {
    const idx = Math.round((i / (LOBE_COUNT - 1)) * (source.length - 1));
    return source[idx];
  });
}

export function VoiceGlow({
  level = 0,
  processing = false,
  active = true,
  paused = false,
  colors,
  sensitivity = 1.5,
  threshold = 0.04,
  attack = 0.06,
  release = 0.35,
  reach = 0.88,
  spread = 0.82,
  flow = 0.5,
  bend = 0.5,
  idle = 0.14,
  strength = 0.95,
  blur = 14,
  className = "",
  "data-expanded": dataExpanded,
  children,
}: VoiceGlowProps) {
  const rootRef = useRef<HTMLDivElement | null>(null);
  const lobeRefs = useRef<Array<HTMLDivElement | null>>([]);
  const sizeRef = useRef<{ w: number; h: number }>({ w: 416, h: 48 });

  const stateRef = useRef({
    level,
    processing,
    active,
    paused,
    sensitivity,
    threshold,
    attack,
    release,
    reach,
    spread,
    flow,
    bend,
    idle,
    blur,
  });

  stateRef.current = {
    level,
    processing,
    active,
    paused,
    sensitivity,
    threshold,
    attack,
    release,
    reach,
    spread,
    flow,
    bend,
    idle,
    blur,
  };

  const palette = buildPalette(colors);
  const hairlineGradient = `linear-gradient(to right, transparent 2%, ${palette.join(", ")}, transparent 98%)`;

  useEffect(() => {
    const root = rootRef.current;
    if (!root) return;

    const applyLobeSizes = () => {
      const rect = root.getBoundingClientRect();
      const w = Math.max(120, rect.width || 416);
      const h = Math.max(32, rect.height || 48);
      sizeRef.current = { w, h };
      const lobeW = w / 5.2;
      const lobeH = h * 2;
      for (let i = 0; i < LOBE_COUNT; i++) {
        const el = lobeRefs.current[i];
        if (!el) continue;
        el.style.width = `${lobeW.toFixed(2)}px`;
        el.style.height = `${lobeH.toFixed(2)}px`;
      }
    };

    const renderStatic = () => {
      const cfg = stateRef.current;
      const { w } = sizeRef.current;
      const lobeW = w / 5.2;
      const center = (LOBE_COUNT - 1) / 2;
      for (let i = 0; i < LOBE_COUNT; i++) {
        const el = lobeRefs.current[i];
        if (!el) continue;
        const t = (i - center) / center; // -1..1
        const arch = 1 - cfg.bend * 0.48 * t * t;
        const baseX = (0.5 + t * 0.5 * cfg.spread) * w - lobeW * 0.5;
        const sy = Math.max(0.06, cfg.idle * arch + (cfg.processing ? 0.14 : 0));
        const sx = cfg.processing ? 0.72 : 1;
        el.style.transform = `translate3d(${baseX.toFixed(2)}px, 50%, 0px) scale(${sx.toFixed(3)}, ${sy.toFixed(3)})`;
      }
    };

    applyLobeSizes();
    renderStatic();

    const observer = new ResizeObserver(() => {
      applyLobeSizes();
      if (stateRef.current.paused) renderStatic();
    });
    observer.observe(root);

    const reducedMotion = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
    if (reducedMotion) {
      return () => observer.disconnect();
    }

    let rafId = 0;
    let lastTs = performance.now();
    let elapsed = 0;
    let envelope = 0;
    let procBlend = stateRef.current.processing ? 1 : 0;
    const center = (LOBE_COUNT - 1) / 2;

    const frame = (ts: number) => {
      const dt = Math.min(0.1, Math.max(0.001, (ts - lastTs) / 1000));
      lastTs = ts;
      const cfg = stateRef.current;

      if (!cfg.paused) {
        elapsed += dt;

        const rawLevel =
          typeof cfg.level === "function" ? cfg.level() : Number(cfg.level) || 0;
        const gained = rawLevel * cfg.sensitivity;
        const gated =
          gained <= cfg.threshold
            ? 0
            : clamp((gained - cfg.threshold) / (1 - cfg.threshold), 0, 1);

        const tau = gated > envelope ? Math.max(0.01, cfg.attack) : Math.max(0.02, cfg.release);
        const alpha = 1 - Math.exp(-dt / tau);
        envelope += (gated - envelope) * alpha;

        const targetProc = cfg.processing ? 1 : 0;
        const procAlpha = 1 - Math.exp(-dt / 0.22);
        procBlend += (targetProc - procBlend) * procAlpha;

        const { w } = sizeRef.current;
        const lobeW = w / 5.2;
        const sweepCenter = 0.5 + Math.sin(elapsed * 1.45) * 0.34;

        for (let i = 0; i < LOBE_COUNT; i++) {
          const el = lobeRefs.current[i];
          if (!el) continue;

          const norm = (i - center) / center; // -1..1
          const phase = i * 1.37;
          const arch = 1 - cfg.bend * 0.48 * norm * norm;

          // Idle/voice spread position with gentle organic drift
          const driftX =
            Math.sin(elapsed * (0.9 + cfg.flow * 1.1) + phase) * w * 0.032 * cfg.flow;
          const normalX = (0.5 + norm * 0.5 * cfg.spread) * w + driftX;

          // Processing beam gathers lobes tightly around a sweeping center
          const procX = (sweepCenter + norm * 0.14) * w;
          const x = normalX + (procX - normalX) * procBlend - lobeW * 0.5;

          // Per-lobe organic modulation for voice shimmer and idle breathing
          const breathe =
            0.5 +
            0.35 * Math.sin(elapsed * (1.2 + cfg.flow * 1.6) + phase * 1.3) +
            0.15 * Math.cos(elapsed * (2.3 + cfg.flow * 2.1) - phase);
          const voiceWave =
            0.62 + 0.38 * Math.sin(elapsed * 6.5 + phase * 1.7);

          const idleH = cfg.idle * (0.72 + 0.52 * breathe) * arch;
          const voiceH = envelope * cfg.reach * arch * voiceWave;
          const procH = (0.28 + 0.22 * breathe) * (1 - 0.35 * norm * norm);

          const normalSy = idleH + voiceH;
          const sy = clamp(normalSy + (procH - normalSy) * procBlend, 0.05, 1.15);
          const sx = 1 + (0.72 - 1) * procBlend + 0.06 * Math.sin(elapsed * 1.1 + phase);

          el.style.transform = `translate3d(${x.toFixed(2)}px, 50%, 0px) scale(${sx.toFixed(3)}, ${sy.toFixed(3)})`;
        }
      }

      rafId = requestAnimationFrame(frame);
    };

    rafId = requestAnimationFrame(frame);
    return () => {
      cancelAnimationFrame(rafId);
      observer.disconnect();
    };
  }, []);

  const overlayOpacity = active ? clamp(strength, 0, 1) : 0;

  return (
    <div
      ref={rootRef}
      data-slot="voice-glow"
      data-expanded={dataExpanded}
      className={`relative isolate ${className}`}
    >
      {children}

      <div
        aria-hidden="true"
        className="pointer-events-none absolute inset-0 overflow-hidden rounded-[inherit] mix-blend-screen transition-opacity duration-500"
        style={{ opacity: overlayOpacity }}
      >
        {palette.map((color, i) => (
          <div
            key={i}
            ref={(el) => {
              lobeRefs.current[i] = el;
            }}
            className="absolute bottom-0 left-0 rounded-[50%] will-change-transform"
            style={{
              background: `radial-gradient(closest-side, ${color}, transparent)`,
              filter: `blur(${blur}px)`,
            }}
          />
        ))}
        <div
          className="absolute inset-x-0 bottom-0 h-[1.5px]"
          style={{
            background: hairlineGradient,
            opacity: 0.72,
          }}
        />
      </div>
    </div>
  );
}
