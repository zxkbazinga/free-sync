import {
  FolderSync,
  LayoutDashboard,
  ScrollText,
  Settings2,
  ShieldAlert,
} from "lucide-react";
import type { ViewKey } from "../types";

const NAV_ITEMS: {
  key: ViewKey;
  label: string;
  icon: React.ReactNode;
}[] = [
  { key: "overview", label: "概览", icon: <LayoutDashboard size={18} /> },
  { key: "tasks", label: "同步任务", icon: <FolderSync size={18} /> },
  { key: "activity", label: "传输记录", icon: <ScrollText size={18} /> },
  { key: "conflicts", label: "冲突与备份", icon: <ShieldAlert size={18} /> },
  { key: "settings", label: "设置", icon: <Settings2 size={18} /> },
];

interface Props {
  view: ViewKey;
  onChange: (view: ViewKey) => void;
  taskCount: number;
  errorCount: number;
  conflictCount: number;
  version: string;
}

export function Sidebar({
  view,
  onChange,
  taskCount,
  errorCount,
  conflictCount,
  version,
}: Props) {
  return (
    <aside className="sidebar">
      <div className="sidebar-brand">
        <div className="brand-mark">
          <FolderSync size={21} strokeWidth={2.3} />
        </div>
        <div className="brand-text">
          <strong>FreeSync</strong>
          <span>文件同步中心</span>
        </div>
      </div>

      <nav className="sidebar-nav">
        <div className="nav-caption">工作区</div>
        {NAV_ITEMS.map((item) => (
          <button
            key={item.key}
            className={`nav-item ${view === item.key ? "active" : ""}`}
            onClick={() => onChange(item.key)}
          >
            {item.icon}
            <span>{item.label}</span>
            {item.key === "tasks" && taskCount > 0 && (
              <em className="nav-count">{taskCount}</em>
            )}
            {item.key === "conflicts" && conflictCount > 0 && (
              <em className="nav-count nav-count-warn">{conflictCount}</em>
            )}
          </button>
        ))}
      </nav>

      <div className="sidebar-footer">
        <div className="health-row">
          <span className={`health-dot ${errorCount > 0 ? "bad" : ""}`} />
          <div>
            <strong>{errorCount > 0 ? `${errorCount} 个任务异常` : "一切正常"}</strong>
            <span>FreeSync v{version}</span>
          </div>
        </div>
      </div>
    </aside>
  );
}
