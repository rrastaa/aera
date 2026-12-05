import {
  LayoutDashboard,
  MessageCircle,
  CheckSquare,
  CalendarDays,
  Brain,
  Library,
  History,
  ChartNoAxesCombined,
  Settings,
  Sparkles,
  type LucideIcon,
  DiagramFlowHorizontalIcon,
} from "lucide-react";

// Tipe halaman yang tersedia di AERA
export type Page =
  | "dashboard"
  | "chat"
  | "tasks"
  | "scheduling"
  | "flows"
  | "memory"
  | "knowledge"
  | "history"
  | "insights"
  | "settings";

// Struktur setiap item navigation
interface NavItem {
  id: Page;
  label: string;
  icon: LucideIcon;
}

// Navigation utama
const workspaceItems: NavItem[] = [
  { id: "dashboard", label: "Dashboard", icon: LayoutDashboard },
  { id: "chat", label: "AI Chat", icon: MessageCircle },
  { id: "tasks", label: "Tasks", icon: CheckSquare },
  { id: "scheduling", label: "Scheduling", icon: CalendarDays },
  { id: "flows", label: "Flows", icon: DiagramFlowHorizontalIcon },
];

// Navigation personal
const personalItems: NavItem[] = [
  { id: "memory", label: "Memory", icon: Brain },
  { id: "knowledge", label: "Knowledge", icon: Library },
  { id: "history", label: "History", icon: History },
  { id: "insights", label: "Insights", icon: ChartNoAxesCombined },
];

// Props untuk menghubungkan Sidebar dengan App
interface SidebarProps {
  activePage: Page;
  hoveredPage?: Page | null;
  onNavigate: (page: Page) => void;
}

// Komponen navigation item dengan animasi gradasi cahaya dari kiri ke kanan saat hover
function NavigationItem({
  item,
  active,
  hovered,
  onClick,
}: {
  item: NavItem;
  active: boolean;
  hovered: boolean;
  onClick: () => void;
}) {
  const Icon = item.icon;

  return (
    <button
      type="button"
      data-nav-page={item.id}
      className={`group relative flex w-full cursor-pointer items-center gap-3 overflow-hidden rounded-[9px] bg-transparent px-3 py-2.5 text-left text-[13px] font-medium transition-colors duration-200 outline-none focus-visible:outline-none ${
        active
          ? hovered
            ? "text-[#cfe2ff]"
            : "text-[#b8d3ff]"
          : hovered
            ? "text-text"
            : "text-text-secondary hover:text-text"
      }`}
      onClick={onClick}
    >
      {/* Lapisan gradasi cahaya kiri -> kanan (tetap menyala saat active maupun saat di-hover) */}
      <span
        aria-hidden="true"
        className={`pointer-events-none absolute inset-0 origin-left rounded-[9px] transition-[transform,opacity] duration-250 ease-out ${
          active
            ? hovered
              ? "bg-gradient-to-r from-[rgba(160,202,255,0.34)] via-[rgba(115,165,255,0.14)] to-transparent"
              : "bg-gradient-to-r from-[rgba(145,190,255,0.26)] via-[rgba(107,156,255,0.10)] to-transparent"
            : "bg-gradient-to-r from-[rgba(130,178,255,0.24)] via-[rgba(107,156,255,0.09)] to-transparent"
        } ${
          active || hovered
            ? "scale-x-100 opacity-100"
            : "scale-x-0 opacity-0 group-hover:scale-x-100 group-hover:opacity-100"
        }`}
      />

      <Icon
        size={18}
        strokeWidth={1.8}
        className={`relative z-10 transition-colors duration-200 ${
          active
            ? hovered
              ? "text-[#cfe2ff]"
              : "text-[#b8d3ff]"
            : hovered
              ? "text-[#b8d3ff]"
              : "group-hover:text-[#9ec2ff]"
        }`}
      />
      <span className="relative z-10">{item.label}</span>
    </button>
  );
}

// Sidebar utama AERA (dirender di floating sidebar window terpisah)
export default function Sidebar({
  activePage,
  hoveredPage = null,
  onNavigate,
}: SidebarProps) {
  return (
    <aside className="scrollbar-transparent flex h-full w-full flex-col overflow-x-hidden overflow-y-auto rounded-[18px] border border-[rgba(155,190,255,0.2)] bg-gradient-to-b from-[rgba(22,36,64,0.95)] to-[rgba(13,22,40,0.94)] px-[14px] pt-[18px] pb-4 shadow-[inset_0_1px_0_rgba(255,255,255,0.1)] backdrop-blur-[28px] backdrop-saturate-[140%]">
      {/* Brand identity (area drag window macOS) */}
      <div
        className="mb-[22px] flex shrink-0 select-none items-center gap-3 px-2.5 py-1"
        data-tauri-drag-region
      >
        <div
          className="flex h-[34px] w-[34px] items-center justify-center rounded-[11px] bg-gradient-to-br from-[#79aaff] to-[#3978e8] text-white shadow-[0_4px_16px_rgba(57,120,232,0.25)]"
          data-tauri-drag-region
        >
          <Sparkles size={20} />
        </div>

        <span
          className="text-[19px] font-bold tracking-[0.08em]"
          data-tauri-drag-region
        >
          AERA
        </span>
      </div>

      {/* Workspace navigation */}
      <div className="mb-5 flex flex-col gap-[5px]">
        <span className="mb-[9px] px-[11px] text-[10px] font-bold tracking-[0.12em] text-text-muted">
          WORKSPACE
        </span>

        {workspaceItems.map((item) => (
          <NavigationItem
            key={item.id}
            item={item}
            active={activePage === item.id}
            hovered={hoveredPage === item.id}
            onClick={() => onNavigate(item.id)}
          />
        ))}
      </div>

      {/* Personal navigation */}
      <div className="mb-5 flex flex-col gap-[5px]">
        <span className="mb-[9px] px-[11px] text-[10px] font-bold tracking-[0.12em] text-text-muted">
          PERSONAL
        </span>

        {personalItems.map((item) => (
          <NavigationItem
            key={item.id}
            item={item}
            active={activePage === item.id}
            hovered={hoveredPage === item.id}
            onClick={() => onNavigate(item.id)}
          />
        ))}
      </div>

      {/* Settings navigation */}
      <div className="mt-auto border-t border-border pt-4">
        <NavigationItem
          item={{
            id: "settings",
            label: "Settings",
            icon: Settings,
          }}
          active={activePage === "settings"}
          hovered={hoveredPage === "settings"}
          onClick={() => onNavigate("settings")}
        />
      </div>
    </aside>
  );
}
