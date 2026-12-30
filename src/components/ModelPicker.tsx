import { useEffect, useMemo, useRef, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  ArrowDown01Icon,
  Loading03Icon,
  RefreshIcon,
  Search01Icon,
  Tick02Icon,
} from "@hugeicons/core-free-icons";
import type { ModelOption } from "../lib/types";

interface ModelPickerProps {
  id: string;
  value: string;
  placeholder: string;
  disabled?: boolean;
  models: ModelOption[];
  loading: boolean;
  error: string | null;
  onChange: (modelId: string) => void;
  onRefresh: () => void;
}

const FOCUS_RING =
  "focus-visible:outline focus-visible:outline-1 focus-visible:outline-white/25 focus-visible:outline-offset-1";

export function ModelPicker({
  id,
  value,
  placeholder,
  disabled = false,
  models,
  loading,
  error,
  onChange,
  onRefresh,
}: ModelPickerProps) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const containerRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (!open) return;
    setQuery("");
    const timer = window.setTimeout(() => searchRef.current?.focus(), 0);
    const onPointerDown = (event: MouseEvent) => {
      if (containerRef.current && !containerRef.current.contains(event.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setOpen(false);
      }
    };
    document.addEventListener("mousedown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      window.clearTimeout(timer);
      document.removeEventListener("mousedown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);

  const activeOption = useMemo(
    () => models.find((m) => m.id === value) ?? null,
    [models, value]
  );

  const trimmedQuery = query.trim();
  const filtered = useMemo(() => {
    if (!trimmedQuery) return models;
    const q = trimmedQuery.toLowerCase();
    return models.filter(
      (m) => m.id.toLowerCase().includes(q) || m.label.toLowerCase().includes(q)
    );
  }, [models, trimmedQuery]);

  const exactMatchExists =
    trimmedQuery.length > 0 &&
    models.some((m) => m.id.toLowerCase() === trimmedQuery.toLowerCase());

  function selectModel(nextId: string) {
    onChange(nextId);
    setOpen(false);
  }

  return (
    <div ref={containerRef} className="relative">
      <div className="flex items-center gap-1.5">
        <button
          id={id}
          type="button"
          disabled={disabled}
          aria-haspopup="listbox"
          aria-expanded={open}
          onClick={() => setOpen((prev) => !prev)}
          className={`flex h-9 min-w-0 flex-1 items-center justify-between gap-2 rounded-[9px] border border-white/[0.08] bg-[#0B0B0D] px-3 text-left transition-colors hover:border-white/20 disabled:cursor-not-allowed disabled:opacity-60 ${FOCUS_RING}`}
        >
          <span className="min-w-0 flex-1 truncate text-xs text-[#F5F5F7]">
            {value || placeholder}
          </span>
          <span className="flex shrink-0 items-center gap-1.5">
            {activeOption?.is_free && (
              <span className="rounded bg-emerald-400/10 px-1.5 py-0.5 text-[10px] text-emerald-400">
                Free
              </span>
            )}
            <HugeiconsIcon icon={ArrowDown01Icon}
              className={`h-3.5 w-3.5 text-[#8E8E93] transition-transform duration-150 ${
                open ? "rotate-180" : ""
              }`}
              strokeWidth={1.75}
            />
          </span>
        </button>

        <button
          type="button"
          disabled={disabled || loading}
          title="Refresh available models"
          aria-label="Refresh available models"
          onClick={onRefresh}
          className={`flex h-9 w-9 shrink-0 items-center justify-center rounded-[9px] border border-white/[0.08] bg-[#0B0B0D] text-[#A1A1A6] transition-colors hover:border-white/20 hover:text-[#F5F5F7] disabled:cursor-not-allowed disabled:opacity-50 ${FOCUS_RING}`}
        >
          {loading ? (
            <HugeiconsIcon icon={Loading03Icon} className="h-3.5 w-3.5 animate-spin" strokeWidth={1.75} />
          ) : (
            <HugeiconsIcon icon={RefreshIcon} className="h-3.5 w-3.5" strokeWidth={1.75} />
          )}
        </button>
      </div>

      {open && (
        <div className="absolute left-0 right-0 z-30 mt-1.5 overflow-hidden rounded-[12px] border border-white/[0.1] bg-[#161618]">
          <div className="flex items-center gap-2 border-b border-white/[0.06] px-3 py-2">
            <HugeiconsIcon icon={Search01Icon} className="h-3.5 w-3.5 shrink-0 text-[#8E8E93]" strokeWidth={1.75} />
            <input
              ref={searchRef}
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  if (filtered.length > 0 && !exactMatchExists) {
                    selectModel(filtered[0].id);
                  } else if (trimmedQuery) {
                    selectModel(trimmedQuery);
                  }
                }
              }}
              placeholder="Search vision models or type custom ID..."
              className="w-full bg-transparent text-xs text-[#F5F5F7] placeholder-[#6E6E73] outline-none"
            />
          </div>

          <div role="listbox" className="max-h-60 overflow-y-auto py-1">
            {loading && models.length === 0 && (
              <div className="flex items-center gap-2 px-3 py-3 text-xs text-[#8E8E93]">
                <HugeiconsIcon icon={Loading03Icon} className="h-3.5 w-3.5 animate-spin" strokeWidth={1.75} />
                Loading models from provider...
              </div>
            )}

            {!loading && error && models.length === 0 && (
              <div className="px-3 py-2.5 text-xs text-[#A1A1A6]">
                Could not fetch model list ({error}). Type a custom model ID above.
              </div>
            )}

            {filtered.map((model) => {
              const selected = model.id === value;
              return (
                <button
                  key={model.id}
                  type="button"
                  role="option"
                  aria-selected={selected}
                  onClick={() => selectModel(model.id)}
                  className={`flex w-full items-center gap-2.5 px-3 py-2 text-left transition-colors ${
                    selected ? "bg-white/[0.06]" : "hover:bg-white/[0.035]"
                  }`}
                >
                  <span className="flex h-4 w-4 shrink-0 items-center justify-center">
                    {selected && <HugeiconsIcon icon={Tick02Icon} className="h-3.5 w-3.5 text-sky-400" strokeWidth={2.25} />}
                  </span>
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-xs font-medium text-[#F5F5F7]">
                      {model.label}
                    </div>
                    {model.label !== model.id && (
                      <div className="truncate text-[10px] text-[#8E8E93]">
                        {model.id}
                      </div>
                    )}
                  </div>
                  <div className="flex shrink-0 items-center gap-1">
                    {model.is_free && (
                      <span className="rounded bg-emerald-400/10 px-1.5 py-0.5 text-[10px] text-emerald-400">
                        Free
                      </span>
                    )}
                    {!model.supports_vision && (
                      <span className="rounded bg-white/[0.05] px-1.5 py-0.5 text-[10px] text-[#8E8E93]">
                        Text
                      </span>
                    )}
                  </div>
                </button>
              );
            })}

            {!loading && !error && filtered.length === 0 && !trimmedQuery && (
              <div className="px-3 py-2.5 text-xs text-[#8E8E93]">
                No models returned. Type a custom model ID above.
              </div>
            )}

            {trimmedQuery && !exactMatchExists && (
              <button
                type="button"
                onClick={() => selectModel(trimmedQuery)}
                className="flex w-full items-center gap-2 border-t border-white/[0.06] px-3 py-2 text-left text-xs text-[#F5F5F7] transition-colors hover:bg-white/[0.04]"
              >
                <span className="text-[11px] text-sky-400">Use</span>
                <span className="truncate text-xs">{trimmedQuery}</span>
              </button>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
