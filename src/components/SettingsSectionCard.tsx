import { useState, type ReactNode } from "react";
import { ChevronDown, type LucideIcon } from "lucide-react";
import SmoothCollapse from "./SmoothCollapse";
import { usePersistentState } from "../services/uiPreferences";

interface SettingsSectionCardProps {
  title: string;
  description: string;
  icon: LucideIcon;
  badge?: string;
  defaultOpen?: boolean;
  storageKey?: string;
  children: ReactNode;
}

export default function SettingsSectionCard({
  title,
  description,
  icon: Icon,
  badge,
  defaultOpen = false,
  storageKey,
  children,
}: SettingsSectionCardProps) {
  const [persistedOpen, setPersistedOpen] = usePersistentState<boolean>(
    storageKey ? `settings:card:${storageKey}` : `settings:card:${title.toLowerCase()}`,
    defaultOpen,
    (v): v is boolean => typeof v === "boolean",
  );
  const [localOpen, setLocalOpen] = useState(defaultOpen);

  const open = storageKey ? persistedOpen : localOpen;
  const toggleOpen = () => {
    if (storageKey) {
      setPersistedOpen((prev) => !prev);
    } else {
      setLocalOpen((prev) => !prev);
    }
  };

  return (
    <section className="mb-4 rounded-[16px] border border-border bg-surface transition-colors duration-200 hover:border-border-strong">
      <button
        type="button"
        onClick={toggleOpen}
        aria-expanded={open}
        className={`flex w-full cursor-pointer items-center justify-between gap-4 px-5 py-4 text-left transition-colors duration-200 hover:bg-surface-hover ${
          open ? "rounded-t-[16px]" : "rounded-[16px]"
        }`}
      >
        <div className="flex min-w-0 items-center gap-3.5">
          <div className="grid h-9 w-9 shrink-0 place-items-center rounded-[11px] border border-border bg-elevated text-accent">
            <Icon size={17} />
          </div>
          <div className="min-w-0">
            <div className="flex items-center gap-2">
              <span className="text-[14px] font-semibold text-text">{title}</span>
              {badge && (
                <span className="rounded-full border border-border bg-elevated px-2 py-0.5 text-[10px] font-medium text-text-secondary">
                  {badge}
                </span>
              )}
            </div>
            <p className="m-0 mt-0.5 truncate text-[12px] text-text-muted">
              {description}
            </p>
          </div>
        </div>

        <ChevronDown
          size={17}
          className={`shrink-0 text-text-muted transition-transform duration-300 ease-[cubic-bezier(0.22,1,0.36,1)] ${
            open ? "rotate-180 text-accent" : ""
          }`}
        />
      </button>

      <SmoothCollapse open={open} durationMs={340}>
        <div className="rounded-b-[16px] border-t border-border bg-bg px-5 py-5">
          {children}
        </div>
      </SmoothCollapse>
    </section>
  );
}
