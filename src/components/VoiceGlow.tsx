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
  /** Optional 7-band Hz spectrum energies (0..1) driving each lobe independently. */
  bands?: readonly number[] | (() => readonly number[] | null | undefined);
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
  bands,
  processing = false,
  active = true,
  paused = false,
  colors,
  sensitivity = 1.35,
  threshold = 0.04,
  attack = 0.045,
  release = 0.22,
  reach = 1.08,
  spread = 0.82,
  flow = 0.5,
  bend = 0.5,
  idle = 0.11,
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
    bands,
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
    bands,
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
    const envelopes = new Float32Array(LOBE_COUNT);
    const smoothedBands = new Float32Array(LOBE_COUNT);
    let procBlend = stateRef.current.processing ? 1 : 0;
    const center = (LOBE_COUNT - 1) / 2;

    const frame = (ts: number) => {
      const dt = Math.min(0.1, Math.max(0.001, (ts - lastTs) / 1000));
      lastTs = ts;
      const cfg = stateRef.current;

      if (!cfg.paused) {
        elapsed += dt;

        const rawBands =
          typeof cfg.bands === "function" ? cfg.bands() : cfg.bands;
        const hasBands = Array.isArray(rawBands) && rawBands.length >= LOBE_COUNT;

        let fallbackGated = 0;
        let peakBand = 0;
        if (hasBands) {
          // Light neighbor blending keeps waves liquid while preserving Hz separation.
          for (let i = 0; i < LOBE_COUNT; i++) {
            const cur = clamp(Number(rawBands[i]) || 0, 0, 1);
            const left = i > 0 ? clamp(Number(rawBands[i - 1]) || 0, 0, 1) : cur;
            const right =
              i + 1 < LOBE_COUNT ? clamp(Number(rawBands[i + 1]) || 0, 0, 1) : cur;
            const blended = cur * 0.78 + left * 0.11 + right * 0.11;
            smoothedBands[i] = blended;
            if (blended > peakBand) peakBand = blended;
          }
        } else {
          const rawLevel =
            typeof cfg.level === "function" ? cfg.level() : Number(cfg.level) || 0;
          const gained = rawLevel * cfg.sensitivity;
          fallbackGated =
            gained <= cfg.threshold
              ? 0
              : clamp((gained - cfg.threshold) / (1 - cfg.threshold), 0, 1);
        }

        // Let real spoken voice temporarily override the sweeping beam while acting.
        const voiceOverride =
          hasBands && peakBand * cfg.sensitivity > cfg.threshold
            ? clamp((peakBand * cfg.sensitivity - cfg.threshold) * 1.6, 0, 1)
            : 0;
        const targetProc = cfg.processing ? 1 - voiceOverride : 0;
        const procAlpha = 1 - Math.exp(-dt / (voiceOverride > 0.1 ? 0.08 : 0.22));
        procBlend += (targetProc - procBlend) * procAlpha;

        const { w } = sizeRef.current;
        const lobeW = w / 5.2;
        const sweepCenter = 0.5 + Math.sin(elapsed * 1.45) * 0.34;

        for (let i = 0; i < LOBE_COUNT; i++) {
          const el = lobeRefs.current[i];
          if (!el) continue;

          const norm = (i - center) / center; // -1..1
          const phase = i * 1.37;
          const arch = 1 - cfg.bend * 0.38 * norm * norm;

          let target = fallbackGated;
          if (hasBands) {
            const gained = smoothedBands[i] * cfg.sensitivity;
            target =
              gained <= cfg.threshold
                ? 0
                : clamp((gained - cfg.threshold) / (1 - cfg.threshold), 0, 1);
          }

          const tau =
            target > envelopes[i]
              ? Math.max(0.01, cfg.attack)
              : Math.max(0.02, cfg.release);
          const alpha = 1 - Math.exp(-dt / tau);
          envelopes[i] += (target - envelopes[i]) * alpha;
          const env = envelopes[i];

          // Idle/voice spread position with gentle organic drift
          const driftX =
            Math.sin(elapsed * (0.9 + cfg.flow * 1.1) + phase) * w * 0.026 * cfg.flow;
          const normalX = (0.5 + norm * 0.5 * cfg.spread) * w + driftX;

          // Processing beam gathers lobes tightly around a sweeping center
          const procX = (sweepCenter + norm * 0.14) * w;
          const x = normalX + (procX - normalX) * procBlend - lobeW * 0.5;

          // Keep idle calm so real Hz speech peaks pop cleanly
          const breathe =
            0.5 +
            0.35 * Math.sin(elapsed * (1.1 + cfg.flow * 1.3) + phase * 1.3) +
            0.15 * Math.cos(elapsed * (2.0 + cfg.flow * 1.8) - phase);

          const idleH = cfg.idle * (0.72 + 0.44 * breathe) * arch;
          const voiceH = hasBands
            ? env * cfg.reach * (0.92 + 0.16 * breathe)
            : env * cfg.reach * arch * (0.62 + 0.38 * Math.sin(elapsed * 6.5 + phase * 1.7));
          const procH = (0.28 + 0.22 * breathe) * (1 - 0.35 * norm * norm);

          const normalSy = idleH + voiceH;
          const sy = clamp(normalSy + (procH - normalSy) * procBlend, 0.05, 1.25);
          const sx =
            1 +
            env * 0.22 +
            (0.72 - 1) * procBlend +
            0.05 * Math.sin(elapsed * 1.1 + phase);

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
