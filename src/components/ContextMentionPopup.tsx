import {
  Brain,
  Calendar,
  CheckSquare,
  FileText,
  HelpCircle,
  MessageSquare,
  Sparkles,
  StickyNote,
} from "lucide-react";
import type {
  ContextMentionKind,
  ContextMentionSuggestion,
} from "../services/contextMentions";

interface ContextMentionPopupProps {
  open: boolean;
  suggestions: ContextMentionSuggestion[];
  activeIndex: number;
  selectedKindFilter: ContextMentionKind | null;
  loading: boolean;
  onSelectKindFilter: (kind: ContextMentionKind | null) => void;
  onSelectSuggestion: (item: ContextMentionSuggestion) => void;
  onHoverIndex: (idx: number) => void;
}

const FILTER_TABS: { id: ContextMentionKind | null; label: string }[] = [
  { id: null, label: "All" },
  { id: "task", label: "/t- Tasks" },
  { id: "note", label: "/n- Notes" },
  { id: "file", label: "/f- Files" },
  { id: "schedule", label: "/s- Schedule" },
  { id: "conversation", label: "/c- Chats" },
  { id: "quiz", label: "/q- Quiz" },
  { id: "memory", label: "/m- Memory" },
];

export function renderContextKindIcon(kind: ContextMentionKind, size = 13) {
  switch (kind) {
    case "task":
      return <CheckSquare size={size} className="shrink-0 text-[#7be0b4]" />;
    case "note":
      return <StickyNote size={size} className="shrink-0 text-[#ffd27d]" />;
    case "file":
      return <FileText size={size} className="shrink-0 text-[#8eb4ff]" />;
    case "schedule":
      return <Calendar size={size} className="shrink-0 text-[#c4a7ff]" />;
    case "conversation":
      return <MessageSquare size={size} className="shrink-0 text-[#7fd8ff]" />;
    case "quiz":
      return <HelpCircle size={size} className="shrink-0 text-[#ff9bb0]" />;
    case "memory":
      return <Brain size={size} className="shrink-0 text-[#a8f0c6]" />;
    case "smart":
    default:
      return <Sparkles size={size} className="shrink-0 text-[#9fc0ff]" />;
  }
}

export default function ContextMentionPopup({
  open,
  suggestions,
  activeIndex,
  selectedKindFilter,
  loading,
  onSelectKindFilter,
  onSelectSuggestion,
  onHoverIndex,
}: ContextMentionPopupProps) {
  if (!open) return null;

  return (
    <div
      className="mb-2 overflow-hidden rounded-2xl border border-[#2c3f63] bg-[#0e172a]/95 shadow-[0_18px_42px_rgba(2,6,18,0.65)] backdrop-blur-md"
      role="listbox"
      aria-label="Context references"
    >
      <div className="flex flex-wrap items-center gap-1 border-b border-white/[0.06] px-2.5 py-2">
        {FILTER_TABS.map((tab) => {
          const active = selectedKindFilter === tab.id;
          return (
            <button
              key={tab.label}
              type="button"
              onMouseDown={(e) => {
                e.preventDefault();
                onSelectKindFilter(tab.id);
              }}
              className={`cursor-pointer rounded-lg border px-2 py-0.5 text-[10.5px] font-medium transition-colors ${
                active
                  ? "border-[#6e97ff] bg-[rgba(110,151,255,0.2)] text-[#e3ecff]"
                  : "border-transparent bg-white/[0.03] text-[#8ca0c2] hover:bg-white/[0.07] hover:text-[#d5e1f7]"
              }`}
            >
              {tab.label}
            </button>
          );
        })}
      </div>

      <div className="max-h-[240px] overflow-y-auto p-1.5">
        {loading && suggestions.length === 0 ? (
          <div className="px-3 py-4 text-center text-[11.5px] text-[#8295b5]">
            Searching workspace…
          </div>
        ) : suggestions.length === 0 ? (
          <div className="px-3 py-4 text-center text-[11.5px] text-[#8295b5]">
            No matching tasks, notes, files, or references found.
          </div>
        ) : (
          suggestions.map((item, idx) => {
            const isActive = idx === activeIndex;
            return (
              <button
                key={`${item.kind}:${item.id}:${item.filter ?? ""}`}
                type="button"
                role="option"
                aria-selected={isActive}
                onMouseEnter={() => onHoverIndex(idx)}
                onMouseDown={(e) => {
                  e.preventDefault();
                  onSelectSuggestion(item);
                }}
                className={`flex w-full cursor-pointer items-center justify-between gap-2.5 rounded-xl border-none px-2.5 py-2 text-left transition-colors ${
                  isActive
                    ? "bg-[rgba(100,143,255,0.18)] text-[#f0f5ff]"
                    : "bg-transparent text-[#c8d5ec] hover:bg-white/[0.05]"
                }`}
              >
                <div className="flex min-w-0 flex-1 items-center gap-2.5">
                  {renderContextKindIcon(item.kind, 14)}
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-[12px] font-medium">
                      {item.label}
                    </div>
                    <div className="truncate text-[10.5px] text-[#7f92b2]">
                      {item.subtitle}
                    </div>
                  </div>
                </div>
                <span className="shrink-0 rounded-md border border-[#2d3e5e] bg-[#132038] px-1.5 py-0.5 text-[10px] font-medium text-[#9bb6e8]">
                  {item.badge}
                </span>
              </button>
            );
          })
        )}
      </div>
    </div>
  );
}
