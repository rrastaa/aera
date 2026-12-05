import { useEffect, useMemo, useRef, useState } from "react";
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
  emptyText?: string;
  onChange: (value: string) => void;
}

// Dropdown solid dark-navy yang konsisten di seluruh halaman Settings (tanpa efek glass)
export default function SolidSelect({
  id,
  value,
  options,
  placeholder = "Choose an option",
  searchable = false,
  allowClear = false,
  clearLabel = "None",
  emptyText = "No options available.",
  onChange,
}: SolidSelectProps) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const containerRef = useRef<HTMLDivElement | null>(null);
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

    function handleClickOutside(event: MouseEvent) {
      if (
        containerRef.current &&
        !containerRef.current.contains(event.target as Node)
      ) {
        setOpen(false);
      }
    }

    function handleEscape(event: KeyboardEvent) {
      if (event.key === "Escape") {
        setOpen(false);
      }
    }

    window.addEventListener("mousedown", handleClickOutside);
    window.addEventListener("keydown", handleEscape);
    return () => {
      cancelAnimationFrame(frame);
      window.removeEventListener("mousedown", handleClickOutside);
      window.removeEventListener("keydown", handleEscape);
    };
  }, [open, searchable]);

  return (
    <div ref={containerRef} className="model-select">
      <button
        id={id}
        type="button"
        className={`model-select-trigger ${open ? "open" : ""}`}
        aria-haspopup="listbox"
        aria-expanded={open}
        onClick={() => setOpen((prev) => !prev)}
      >
        <span className={selectedLabel ? "model-select-value" : "model-select-placeholder"}>
          {selectedLabel || placeholder}
        </span>
        <ChevronDown size={15} className="model-select-chevron" />
      </button>

      {open && (
        <div className="model-select-menu" role="listbox" aria-labelledby={id}>
          {searchable && (
            <div className="model-select-search">
              <Search size={13} className="model-select-search-icon" aria-hidden="true" />
              <input
                ref={searchInputRef}
                type="text"
                className="model-select-search-input"
                value={query}
                onChange={(event) => setQuery(event.target.value)}
                placeholder="Search models..."
                autoComplete="off"
                autoCorrect="off"
                autoCapitalize="off"
                spellCheck={false}
                aria-label="Search models"
              />
              {query && (
                <button
                  type="button"
                  className="model-select-search-clear"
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

          <div className="model-select-options">
            {allowClear && (
              <button
                type="button"
                role="option"
                aria-selected={!value}
                className={`model-select-option ${!value ? "selected" : ""}`}
                onClick={() => {
                  onChange("");
                  setOpen(false);
                }}
              >
                <span className="model-select-option-muted">{clearLabel}</span>
                {!value && <Check size={14} className="model-select-check" />}
              </button>
            )}

            {filteredOptions.length === 0 ? (
              <div className="model-select-empty">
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
                    className={`model-select-option ${isSelected ? "selected" : ""}`}
                    onClick={() => {
                      onChange(option.value);
                      setOpen(false);
                    }}
                  >
                    <span>{option.label}</span>
                    {isSelected && <Check size={14} className="model-select-check" />}
                  </button>
                );
              })
            )}
          </div>
        </div>
      )}
    </div>
  );
}
