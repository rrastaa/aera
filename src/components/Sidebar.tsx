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
} from "lucide-react";

// Tipe halaman yang tersedia di AERA
export type Page =
  | "dashboard"
  | "chat"
  | "tasks"
  | "scheduling"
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
  onNavigate: (page: Page) => void;
}

// Komponen navigation item
function NavigationItem({
  item,
  active,
  onClick,
}: {
  item: NavItem;
  active: boolean;
  onClick: () => void;
}) {
  const Icon = item.icon;

  return (
    <button
      className={`sidebar-nav-item ${active ? "active" : ""}`}
      onClick={onClick}
    >
      <Icon size={18} strokeWidth={1.8} />
      <span>{item.label}</span>
    </button>
  );
}

// Sidebar utama AERA
export default function Sidebar({ activePage, onNavigate }: SidebarProps) {
  return (
    <aside className="sidebar">
      {/* Brand identity (area drag window macOS) */}
      <div className="sidebar-brand" data-tauri-drag-region>
        <div className="sidebar-logo" data-tauri-drag-region>
          <Sparkles size={20} />
        </div>

        <span className="sidebar-brand-name" data-tauri-drag-region>
          AERA
        </span>
      </div>

      {/* Workspace navigation */}
      <div className="sidebar-section">
        <span className="sidebar-section-label">WORKSPACE</span>

        {workspaceItems.map((item) => (
          <NavigationItem
            key={item.id}
            item={item}
            active={activePage === item.id}
            onClick={() => onNavigate(item.id)}
          />
        ))}
      </div>

      {/* Personal navigation */}
      <div className="sidebar-section">
        <span className="sidebar-section-label">PERSONAL</span>

        {personalItems.map((item) => (
          <NavigationItem
            key={item.id}
            item={item}
            active={activePage === item.id}
            onClick={() => onNavigate(item.id)}
          />
        ))}
      </div>

      {/* Settings navigation */}
      <div className="sidebar-bottom">
        <NavigationItem
          item={{
            id: "settings",
            label: "Settings",
            icon: Settings,
          }}
          active={activePage === "settings"}
          onClick={() => onNavigate("settings")}
        />
      </div>
    </aside>
  );
}
