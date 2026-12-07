import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Check, ChevronDown, Search, X } from "lucide-react";

export interface SelectOption {
  value: string;
  label: string;
}

interface SolidSelectProps {
  id: string;
  value: string;
  options: SelectOption[];
  placeholder?: string;
  searchable?: boolean;
  allowClear?: boolean;
  clearLabel?: string;
  allowCustomValue?: boolean;
  emptyText?: string;
  menuPlacement?: "bottom" | "top";
  onChange: (value: string) => void;
}

interface MenuGeometry {
  placement: "bottom" | "top";
  left: number;
  width: number;
  top?: number;
  bottom?: number;
  listMaxHeight: number;
}

const MENU_GAP_PX = 6;
const VIEWPORT_MARGIN_PX = 12;
const DEFAULT_LIST_MAX_HEIGHT = 220;

// Dropdown solid dark-navy berbasis Portal (anti tertutup card/overflow di bawahnya di seluruh halaman)
export default function SolidSelect({
  id,
  value,
  options,
  placeholder = "Choose an option",
  searchable = false,
  allowClear = false,
  clearLabel = "None",
  allowCustomValue = false,
  emptyText = "No options available.",
  menuPlacement = "bottom",
  onChange,
}: SolidSelectProps) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [geometry, setGeometry] = useState<MenuGeometry | null>(null);

  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const menuRef = useRef<HTMLDivElement | null>(null);
  const searchInputRef = useRef<HTMLInputElement | null>(null);

  const normalizedOptions = useMemo(() => {
    if (value && !options.some((opt) => opt.value === value)) {
      return [{ value, label: value }, ...options];
    }
    return options;
  }, [options, value]);

  const selectedLabel = useMemo(() => {
    return normalizedOptions.find((opt) => opt.value === value)?.label ?? "";
  }, [normalizedOptions, value]);

  const filteredOptions = useMemo(() => {
    if (!searchable) return normalizedOptions;
    const q = query.trim().toLowerCase();
    if (!q) return normalizedOptions;
    return normalizedOptions.filter(
      (opt) =>
        opt.label.toLowerCase().includes(q) ||
        opt.value.toLowerCase().includes(q),
    );
  }, [normalizedOptions, query, searchable]);

  const updateGeometry = useCallback(() => {
    const trigger = triggerRef.current;
    if (!trigger) return;

    const rect = trigger.getBoundingClientRect();
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const chromeExtra = searchable ? 52 : 12;

    const spaceBelow = vh - rect.bottom - MENU_GAP_PX - VIEWPORT_MARGIN_PX;
    const spaceAbove = rect.top - MENU_GAP_PX - VIEWPORT_MARGIN_PX;

    let placement: "bottom" | "top" = menuPlacement;
    if (menuPlacement === "bottom") {
      if (spaceBelow < 210 && spaceAbove > spaceBelow) {
        placement = "top";
      }
    } else if (spaceAbove < 150 && spaceBelow > spaceAbove) {
      placement = "bottom";
    }

    const availableSpace = placement === "bottom" ? spaceBelow : spaceAbove;
    const listMaxHeight = Math.max(
      96,
      Math.min(DEFAULT_LIST_MAX_HEIGHT, Math.floor(availableSpace - chromeExtra)),
    );

    const width = Math.max(rect.width, 150);
    const maxLeft = Math.max(VIEWPORT_MARGIN_PX, vw - width - VIEWPORT_MARGIN_PX);
    const left = Math.min(Math.max(VIEWPORT_MARGIN_PX, rect.left), maxLeft);

    if (placement === "bottom") {
      setGeometry({
        placement,
        left,
        width,
        top: Math.round(rect.bottom + MENU_GAP_PX),
        listMaxHeight,
      });
    } else {
      setGeometry({
        placement,
        left,
        width,
        bottom: Math.round(vh - rect.top + MENU_GAP_PX),
        listMaxHeight,
      });
    }
  }, [menuPlacement, searchable]);

  useLayoutEffect(() => {
    if (!open) {
      setGeometry(null);
      return;
    }
    updateGeometry();
  }, [open, updateGeometry]);

  useEffect(() => {
    if (!open) {
      setQuery("");
      return;
    }

    const frame = requestAnimationFrame(() => {
      if (searchable) {
        searchInputRef.current?.focus();
      }
    });

    function handleMouseDownOutside(event: MouseEvent) {
      const target = event.target as Node | null;
      if (!target) return;
      if (triggerRef.current?.contains(target)) return;
      if (menuRef.current?.contains(target)) return;
      setOpen(false);
    }

    function handleEscape(event: KeyboardEvent) {
      if (event.key === "Escape") {
        setOpen(false);
        triggerRef.current?.focus();
      }
    }

    // Native macOS menu behavior: close immediately if an ancestor page scrolls,
    // while allowing smooth scrolling inside the dropdown's own option list.
    function handleAnyScroll(event: Event) {
      const target = event.target as Node | null;
      if (target && menuRef.current?.contains(target)) {
        return;
      }
      setOpen(false);
    }

    function handleResize() {
      updateGeometry();
    }

    window.addEventListener("mousedown", handleMouseDownOutside);
    window.addEventListener("keydown", handleEscape);
    window.addEventListener("scroll", handleAnyScroll, true);
    window.addEventListener("resize", handleResize);
    return () => {
      cancelAnimationFrame(frame);
      window.removeEventListener("mousedown", handleMouseDownOutside);
      window.removeEventListener("keydown", handleEscape);
      window.removeEventListener("scroll", handleAnyScroll, true);
      window.removeEventListener("resize", handleResize);
    };
  }, [open, searchable, updateGeometry]);

  const portalMenu =
    open && geometry && typeof document !== "undefined"
      ? createPortal(
          <div
            ref={menuRef}
            data-no-window-drag
            onClick={(e) => e.stopPropagation()}
            style={{
              position: "fixed",
              left: `${geometry.left}px`,
              width: `${geometry.width}px`,
              top: geometry.top !== undefined ? `${geometry.top}px` : undefined,
              bottom:
                geometry.bottom !== undefined ? `${geometry.bottom}px` : undefined,
              zIndex: 9999,
            }}
            className="overflow-hidden rounded-[11px] border border-[#2d3e5e] bg-[#0c1424] shadow-[0_18px_42px_rgba(2,6,16,0.84)]"
            role="listbox"
            aria-labelledby={id}
          >
            {searchable && (
              <div className="relative flex items-center border-b border-[#1e2b45] bg-[#0a111f] p-2">
                <Search
                  size={13}
                  className="pointer-events-none absolute left-[17px] text-text-muted"
                  aria-hidden="true"
                />
                <input
                  ref={searchInputRef}
                  type="text"
                  className="h-8 w-full rounded-[7px] border border-[#263552] bg-[#111c32] pr-7 pl-7 text-[12px] text-[#e8edf8] outline-none focus:border-[#7298ff]"
                  value={query}
                  onChange={(event) => setQuery(event.target.value)}
                  placeholder="Search..."
                  autoComplete="off"
                  autoCorrect="off"
                  autoCapitalize="off"
                  spellCheck={false}
                  aria-label="Search options"
                />
                {query && (
                  <button
                    type="button"
                    className="absolute right-[14px] grid h-[18px] w-[18px] place-items-center rounded border-none bg-white/[0.08] text-text-secondary"
                    onClick={() => {
                      setQuery("");
                      searchInputRef.current?.focus();
                    }}
                    aria-label="Clear search"
                  >
                    <X size={12} />
                  </button>
                )}
              </div>
            )}

            <div
              style={{ maxHeight: `${geometry.listMaxHeight}px` }}
              className="flex flex-col gap-0.5 overflow-y-auto bg-[#0c1424] p-1.5"
            >
              {allowClear && (
                <button
                  type="button"
                  role="option"
                  aria-selected={!value}
                  className={`flex w-full cursor-pointer items-center justify-between gap-2 rounded-[7px] border-none px-2.5 py-2 text-left text-[12px] ${
                    !value
                      ? "bg-[#1b2d50] font-medium text-[#9ec2ff]"
                      : "bg-transparent text-text hover:bg-[#16233d]"
                  }`}
                  onClick={() => {
                    onChange("");
                    setOpen(false);
                  }}
                >
                  <span className="text-text-secondary">{clearLabel}</span>
                  {!value && (
                    <Check size={14} className="shrink-0 text-[#7298ff]" />
                  )}
                </button>
              )}

              {allowCustomValue &&
                query.trim().length > 0 &&
                !/\s/.test(query.trim()) &&
                !normalizedOptions.some((opt) => opt.value === query.trim()) && (
                  <button
                    type="button"
                    role="option"
                    aria-selected={false}
                    className="flex w-full cursor-pointer items-center justify-between gap-2 rounded-[7px] border border-dashed border-[#355084] bg-[#12203b] px-2.5 py-2 text-left text-[11px] text-[#b4cdff] hover:bg-[#192c50]"
                    onClick={() => {
                      onChange(query.trim());
                      setOpen(false);
                    }}
                  >
                    <span className="truncate">
                      Use custom API model ID: <strong>{query.trim()}</strong>{" "}
                      (unverified)
                    </span>
                  </button>
                )}

              {filteredOptions.length === 0 ? (
                <div className="px-3 py-[14px] text-center text-[11px] text-text-muted">
                  {normalizedOptions.length === 0
                    ? emptyText
                    : `No matches for "${query}".`}
                </div>
              ) : (
                filteredOptions.map((option) => {
                  const isSelected = option.value === value;
                  return (
                    <button
                      key={option.value}
                      type="button"
                      role="option"
                      aria-selected={isSelected}
                      className={`flex w-full cursor-pointer items-center justify-between gap-2 rounded-[7px] border-none px-2.5 py-2 text-left text-[12px] ${
                        isSelected
                          ? "bg-[#1b2d50] font-medium text-[#9ec2ff]"
                          : "bg-transparent text-text hover:bg-[#16233d]"
                      }`}
                      onClick={() => {
                        onChange(option.value);
                        setOpen(false);
                      }}
                    >
                      <span>{option.label}</span>
                      {isSelected && (
                        <Check size={14} className="shrink-0 text-[#7298ff]" />
                      )}
                    </button>
                  );
                })
              )}
            </div>
          </div>,
          document.body,
        )
      : null;

  return (
    <div className="relative w-full">
      <button
        ref={triggerRef}
        id={id}
        type="button"
        className={`flex w-full cursor-pointer items-center justify-between gap-2.5 rounded-[9px] border bg-[#0c1424] px-3 py-2.5 text-left text-[12px] text-[#e8edf8] transition-[border-color,background-color] duration-150 hover:border-[#3f557d] hover:bg-[#101b30] focus-visible:border-[#7298ff] focus-visible:shadow-[0_0_0_3px_rgba(114,152,255,0.14)] focus-visible:outline-none ${
          open
            ? "border-[#7298ff] shadow-[0_0_0_3px_rgba(114,152,255,0.14)]"
            : "border-[#2b3a57]"
        }`}
        aria-haspopup="listbox"
        aria-expanded={open}
        onClick={() => setOpen((prev) => !prev)}
      >
        <span
          className={`truncate ${
            selectedLabel ? "text-[#e8edf8]" : "text-text-muted"
          }`}
        >
          {selectedLabel || placeholder}
        </span>
        <ChevronDown
          size={15}
          className={`shrink-0 text-text-secondary transition-transform duration-150 ${
            open ? "rotate-180" : ""
          }`}
        />
      </button>

      {portalMenu}
    </div>
  );
}
