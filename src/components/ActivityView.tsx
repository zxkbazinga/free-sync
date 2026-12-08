import { useMemo, useState } from "react";
import { RotateCcw, Search, ScrollText } from "lucide-react";
import { api } from "../lib/api";
import { formatClock, formatDateTime } from "../lib/format";
import type { LogEntry } from "../types";
import { EmptyState, SectionTitle } from "./ui";

const FILTERS = [
  { key: "all", label: "全部" },
  { key: "success", label: "成功" },
  { key: "info", label: "传输" },
  { key: "warn", label: "警告" },
  { key: "error", label: "错误" },
] as const;

interface Props {
  logs: LogEntry[];
  onNotify: (message: string, tone?: "info" | "success" | "error") => void;
}

export function ActivityView({ logs, onNotify }: Props) {
  const [filter, setFilter] = useState<string>("all");
  const [query, setQuery] = useState("");

  const visible = useMemo(() => {
    return logs.filter((log) => {
      if (filter !== "all" && log.level !== filter) return false;
      if (!query.trim()) return true;
      const haystack = `${log.taskName} ${log.message} ${log.detail ?? ""}`.toLowerCase();
      return haystack.includes(query.trim().toLowerCase());
    });
  }, [logs, filter, query]);

  const clear = async () => {
    if (!window.confirm("确定清空传输记录吗？冲突备份不会受影响。")) return;
    try {
      await api.clearLogs();
      onNotify("传输记录已清空", "success");
    } catch (error) {
      onNotify(`清空失败：${String(error)}`, "error");
    }
  };

  return (
    <div className="view">
      <SectionTitle
        title="传输记录"
        subtitle="所有上传、下载与冲突处理都会记录在这里"
        action={
          <button className="btn btn-secondary" onClick={clear} disabled={logs.length === 0}>
            <RotateCcw size={15} /> 清空记录
          </button>
        }
      />

      <section className="panel">
        <div className="toolbar">
          <div className="chips">
            {FILTERS.map((item) => (
              <button
                key={item.key}
                className={`chip ${filter === item.key ? "active" : ""}`}
                onClick={() => setFilter(item.key)}
              >
                {item.label}
              </button>
            ))}
          </div>
          <div className="search-box">
            <Search size={15} />
            <input
              value={query}
              placeholder="搜索任务或文件名"
              onChange={(event) => setQuery(event.target.value)}
            />
          </div>
        </div>

        {visible.length === 0 ? (
          <EmptyState
            icon={<ScrollText size={28} />}
            title="没有匹配的记录"
            description="同步开始后，上传、下载和冲突处理记录会显示在这里。"
          />
        ) : (
          <div className="log-table">
            <div className="log-table-head">
              <span>时间</span>
              <span>任务</span>
              <span>事件</span>
              <span>详情</span>
            </div>
            {visible.map((log) => (
              <div className="log-row" key={log.id}>
                <span className="log-time" title={formatDateTime(log.timestamp)}>
                  {formatClock(log.timestamp)}
                </span>
                <span className="log-task">{log.taskName}</span>
                <span className="log-message">
                  <i className={`log-dot log-${log.level}`} />
                  {log.message}
                </span>
                <span className="log-detail">{log.detail ?? "—"}</span>
              </div>
            ))}
          </div>
        )}
      </section>
    </div>
  );
}
