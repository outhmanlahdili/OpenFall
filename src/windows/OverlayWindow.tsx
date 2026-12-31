import { useEffect, useRef, useState } from "react";
import { onEvent } from "../lib/tauri";

const cursorImage = new URL("../assets/agent-cursor.jpg", import.meta.url).href;

interface ClickRipple {
  id: number;
  x: number;
  y: number;
  label?: string | null;
}

const RIPPLE_TTL_MS = 640;
const MAX_ACTIVE_RIPPLES = 12;

export function OverlayWindow() {
  const [active, setActive] = useState(false);
  const cursorRef = useRef<HTMLDivElement>(null);
  const [ripples, setRipples] = useState<ClickRipple[]>([]);
  const nextIdRef = useRef(1);
  const timersRef = useRef<Set<number>>(new Set());

  useEffect(() => {
    let disposed = false;
    const unlisteners: Array<() => void> = [];

    const register = (promise: Promise<() => void>) => {
      promise
        .then((unlisten) => {
          if (disposed) {
            unlisten();
          } else {
            unlisteners.push(unlisten);
          }
        })
        .catch(() => {
          // Ignore in non-Tauri preview
        });
    };

    register(
      onEvent("overlay:active", (payload) => {
        setActive(payload.active);
        if (!payload.active) {
          for (const timer of timersRef.current) window.clearTimeout(timer);
          timersRef.current.clear();
          setRipples([]);
        }
      })
    );

    register(
      onEvent("overlay:cursor", ({ x, y }) => {
        const cursor = cursorRef.current;
        if (!cursor || !Number.isFinite(x) || !Number.isFinite(y)) return;
        const scale = window.devicePixelRatio || 1;
        cursor.style.transform = `translate3d(${x / scale}px, ${y / scale}px, 0)`;
      })
    );

    register(
      onEvent("overlay:ripple", (payload) => {
        const dpr = window.devicePixelRatio > 0 ? window.devicePixelRatio : 1;
        const x = payload.x / dpr;
        const y = payload.y / dpr;
        if (!Number.isFinite(x) || !Number.isFinite(y)) return;
        const id = nextIdRef.current++;
        setRipples((prev) => {
          const next = [
            ...prev,
            {
              id,
              x,
              y,
              label: payload.label ?? null,
            },
          ];
          return next.length > MAX_ACTIVE_RIPPLES ? next.slice(-MAX_ACTIVE_RIPPLES) : next;
        });

        const timerId = window.setTimeout(() => {
          timersRef.current.delete(timerId);
          setRipples((prev) => prev.filter((item) => item.id !== id));
        }, RIPPLE_TTL_MS);

        timersRef.current.add(timerId);
      })
    );

    return () => {
      disposed = true;
      for (const unlisten of unlisteners) {
        unlisten();
      }
      for (const timerId of timersRef.current) {
        window.clearTimeout(timerId);
      }
      timersRef.current.clear();
    };
  }, []);

  return (
    <div aria-hidden="true" className="pointer-events-none fixed inset-0 overflow-hidden select-none">
      {/* Perimeter hairline when agent is active */}
      <div
        className={`fixed inset-0 border-[1.5px] border-sky-400/50 transition-opacity duration-200 ${
          active ? "opacity-100" : "opacity-0"
        }`}
      />

      {/* Click ring and optional label tag */}
      {ripples.map((ripple) => (
        <div key={ripple.id} className="pointer-events-none fixed inset-0">
          <span
            style={{ left: ripple.x, top: ripple.y }}
            className="animate-ripple-out fixed h-8 w-8 rounded-full border-[1.5px] border-sky-400 bg-sky-400/[0.08]"
          />
          <span
            style={{ left: ripple.x, top: ripple.y }}
            className="fixed h-1.5 w-1.5 -translate-x-1/2 -translate-y-1/2 rounded-full bg-sky-400"
          />
          {ripple.label && (
            <span
              style={{
                left: `clamp(min(128px, 50vw), ${ripple.x}px, max(50vw, 100vw - 128px))`,
                top: ripple.y < 40 ? ripple.y + 14 : ripple.y - 28,
              }}
              className="animate-label-pop openfall-floating fixed max-w-[min(240px,90vw)] truncate rounded-lg border border-white/[0.12] bg-[#131316] px-2.5 py-1 text-[11px] font-medium text-[#F5F5F7]"
            >
              {ripple.label}
            </span>
          )}
        </div>
      ))}
      <div
        ref={cursorRef}
        className="fixed left-0 top-0 will-change-transform"
        style={{
          visibility: active ? "visible" : "hidden",
          filter: "drop-shadow(0 1px 1px #00283a99) drop-shadow(0 0 4px #42c9ff9c)",
        }}
      >
        {/* The bottom-right point of the supplied artwork is the hotspot. */}
        <img
          src={cursorImage}
          alt=""
          draggable={false}
          className="absolute max-w-none"
          style={{
            width: 44,
            height: 44,
            left: -32.65,
            top: -32.2,
            clipPath: "polygon(11.7% 38.4%, 50.3% 44.1%, 55.6% 19.1%, 74.2% 73.2%)",
          }}
        />
      </div>
    </div>
  );
}
