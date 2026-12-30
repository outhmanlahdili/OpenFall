import { useEffect, useId, useMemo, useRef, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  ArrowDown01Icon,
  Cancel01Icon,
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
  const [activeIndex, setActiveIndex] = useState(-1);
  const listboxId = useId();
  const containerRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const optionRefs = useRef<Array<HTMLButtonElement | null>>([]);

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
      if (event.key === "Escape" && !event.isComposing) {
        event.preventDefault();
        event.stopPropagation();
        setOpen(false);
        triggerRef.current?.focus();
      }
    };
    document.addEventListener("mousedown", onPointerDown);
    document.addEventListener("keydown", onKeyDown, true);
    return () => {
      window.clearTimeout(timer);
      document.removeEventListener("mousedown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown, true);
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

  const showCustomOption = Boolean(trimmedQuery && !exactMatchExists);
  const optionCount = filtered.length + (showCustomOption ? 1 : 0);

  useEffect(() => {
    if (!open) {
      setActiveIndex(-1);
      return;
    }
    if (trimmedQuery) {
      setActiveIndex(optionCount > 0 ? 0 : -1);
      return;
    }
    const selectedIdx = filtered.findIndex((m) => m.id === value);
    setActiveIndex(selectedIdx >= 0 ? selectedIdx : filtered.length > 0 ? 0 : -1);
  }, [open, trimmedQuery, filtered, value, optionCount]);

  useEffect(() => {
    if (!open || activeIndex < 0) return;
    optionRefs.current[activeIndex]?.scrollIntoView({ block: "nearest" });
  }, [open, activeIndex]);

  function selectModel(nextId: string) {
    onChange(nextId);
    setOpen(false);
    triggerRef.current?.focus();
  }

  function handleOptionKeyDown(e: React.KeyboardEvent<HTMLInputElement>) {
    if (e.nativeEvent.isComposing) return;
    if (e.key === "ArrowDown") {
      if (optionCount === 0) return;
      e.preventDefault();
      setActiveIndex((prev) => (prev + 1) % optionCount);
    } else if (e.key === "ArrowUp") {
      if (optionCount === 0) return;
      e.preventDefault();
      setActiveIndex((prev) => (prev <= 0 ? optionCount - 1 : prev - 1));
    } else if (e.key === "Home" && optionCount > 0) {
      e.preventDefault();
      setActiveIndex(0);
    } else if (e.key === "End" && optionCount > 0) {
      e.preventDefault();
      setActiveIndex(optionCount - 1);
    } else if (e.key === "Enter") {
      e.preventDefault();
      if (activeIndex >= 0 && activeIndex < filtered.length) {
        selectModel(filtered[activeIndex].id);
      } else if (activeIndex === filtered.length && showCustomOption) {
        selectModel(trimmedQuery);
      } else if (filtered.length > 0 && !exactMatchExists) {
        selectModel(filtered[0].id);
      } else if (trimmedQuery) {
        selectModel(trimmedQuery);
      }
    }
  }

  const activeDescendantId =
    open && activeIndex >= 0 && activeIndex < optionCount
      ? `${listboxId}-opt-${activeIndex}`
      : undefined;

  return (
    <div ref={containerRef} className="relative">
      <div className="flex items-center gap-1.5">
        <button
          ref={triggerRef}
          id={id}
          type="button"
          disabled={disabled}
          aria-haspopup="listbox"
          aria-expanded={open}
          aria-controls={open ? listboxId : undefined}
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
        <div className="animate-sheet-in absolute left-0 right-0 z-30 mt-1.5 overflow-hidden rounded-[12px] border border-white/[0.1] bg-[#161618]">
          <div className="flex items-center gap-2 border-b border-white/[0.06] px-3 py-2">
            <HugeiconsIcon icon={Search01Icon} className="h-3.5 w-3.5 shrink-0 text-[#8E8E93]" strokeWidth={1.75} />
            <input
              ref={searchRef}
              type="text"
              role="combobox"
              aria-autocomplete="list"
              aria-expanded={open}
              aria-controls={listboxId}
              aria-activedescendant={activeDescendantId}
              aria-label="Search models or enter custom model ID"
              spellCheck={false}
              autoComplete="off"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={handleOptionKeyDown}
              placeholder="Search vision models or type custom ID..."
              className="min-w-0 flex-1 bg-transparent text-xs text-[#F5F5F7] placeholder-[#6E6E73] outline-none"
            />
            {query.length > 0 && (
              <button
                type="button"
                aria-label="Clear search"
                onClick={() => {
                  setQuery("");
                  searchRef.current?.focus();
                }}
                className={`flex h-5 w-5 shrink-0 items-center justify-center rounded text-[#8E8E93] transition-colors hover:bg-white/[0.06] hover:text-[#F5F5F7] ${FOCUS_RING}`}
              >
                <HugeiconsIcon icon={Cancel01Icon} className="h-3 w-3" strokeWidth={1.75} />
              </button>
            )}
          </div>

          <div
            id={listboxId}
            role="listbox"
            aria-label="Available models"
            className="openfall-scroll max-h-60 overflow-y-auto py-1"
          >
            {loading && models.length === 0 && (
              <div className="flex items-center gap-2 px-3 py-3 text-xs text-[#8E8E93]">
                <HugeiconsIcon icon={Loading03Icon} className="h-3.5 w-3.5 animate-spin" strokeWidth={1.75} />
                Loading models from provider...
              </div>
            )}

            {!loading && error && (
              <div
                role="alert"
                className="flex items-start justify-between gap-2 border-b border-white/[0.06] bg-[#1B1315] px-3 py-2 text-xs text-rose-200"
              >
                <span className="min-w-0 flex-1 leading-relaxed [overflow-wrap:anywhere]">
                  {models.length > 0
                    ? `Could not refresh models: ${error}`
                    : `Could not fetch model list: ${error}. You can type a custom model ID above.`}
                </span>
                <button
                  type="button"
                  onClick={onRefresh}
                  className={`shrink-0 rounded-md border border-white/[0.1] bg-[#1F1F24] px-2 py-1 text-[11px] font-medium text-[#F5F5F7] transition-colors hover:bg-[#27272C] ${FOCUS_RING}`}
                >
                  Retry
                </button>
              </div>
            )}

            {filtered.map((model, index) => {
              const selected = model.id === value;
              const highlighted = index === activeIndex;
              return (
                <button
                  key={model.id}
                  ref={(el) => {
                    optionRefs.current[index] = el;
                  }}
                  id={`${listboxId}-opt-${index}`}
                  type="button"
                  role="option"
                  aria-selected={selected}
                  onMouseEnter={() => setActiveIndex(index)}
                  onClick={() => selectModel(model.id)}
                  className={`flex w-full items-center gap-2.5 px-3 py-2 text-left transition-colors ${FOCUS_RING} ${
                    highlighted
                      ? "bg-white/[0.08]"
                      : selected
                        ? "bg-white/[0.045]"
                        : "hover:bg-white/[0.04]"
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

            {showCustomOption && (
              <button
                ref={(el) => {
                  optionRefs.current[filtered.length] = el;
                }}
                id={`${listboxId}-opt-${filtered.length}`}
                type="button"
                role="option"
                aria-selected={false}
                onMouseEnter={() => setActiveIndex(filtered.length)}
                onClick={() => selectModel(trimmedQuery)}
                className={`flex w-full items-center gap-2 border-t border-white/[0.06] px-3 py-2 text-left text-xs text-[#F5F5F7] transition-colors ${FOCUS_RING} ${
                  activeIndex === filtered.length ? "bg-white/[0.08]" : "hover:bg-white/[0.04]"
                }`}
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
