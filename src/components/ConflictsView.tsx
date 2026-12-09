import {
  ArrowDownToLine,
  ArrowUpFromLine,
  ExternalLink,
  FileClock,
  ShieldCheck,
  Trash2,
} from "lucide-react";
import { api } from "../lib/api";
import { formatDateTime } from "../lib/format";
import type { ConflictRecord } from "../types";
import { EmptyState, SectionTitle } from "./ui";

const ACTION_META: Record<
  string,
  { label: string; icon: React.ReactNode; tone: string }
> = {
  localWins: {
    label: "本地版本已覆盖远端",
    icon: <ArrowUpFromLine size={16} />,
    tone: "blue",
  },
  remoteWins: {
    label: "远端版本已覆盖本地",
    icon: <ArrowDownToLine size={16} />,
    tone: "purple",
  },
  remoteDeleted: {
    label: "远端删除，本地已移除",
    icon: <Trash2 size={16} />,
    tone: "orange",
  },
  localDeleted: {
    label: "本地删除，远端已移除",
    icon: <Trash2 size={16} />,
    tone: "orange",
  },
};

interface Props {
  conflicts: ConflictRecord[];
  onNotify: (message: string, tone?: "info" | "success" | "error") => void;
  onRemove: (id: string) => void;
}

export function ConflictsView({ conflicts, onNotify, onRemove }: Props) {
  const openBackup = async (path: string) => {
    try {
      await api.revealPath(path);
    } catch (error) {
      onNotify(`打开备份失败：${String(error)}`, "error");
    }
  };

  const removeRecord = async (id: string) => {
    try {
      await api.deleteConflict(id);
      onRemove(id);
      onNotify("记录已移除，备份文件仍保留在磁盘上", "success");
    } catch (error) {
      onNotify(`删除失败：${String(error)}`, "error");
    }
  };

  return (
    <div className="view">
      <SectionTitle
        title="冲突与备份"
        subtitle="每次覆盖或删除前，旧版本都会自动留存"
        action={
          <div className="badge-soft">
            <ShieldCheck size={15} /> {conflicts.length} 份备份
          </div>
        }
      />

      {conflicts.length === 0 ? (
        <div className="panel">
          <EmptyState
            icon={<FileClock size={30} />}
            title="没有冲突记录"
            description="当两端同时修改同一文件时，旧版本会备份到这里，不会出现静默的数据丢失。"
          />
        </div>
      ) : (
        <div className="conflict-list">
          {conflicts.map((record) => {
            const meta = ACTION_META[record.action] ?? ACTION_META.localWins;
            return (
              <article className="conflict-card" key={record.id}>
                <div className={`conflict-icon tone-${meta.tone}`}>{meta.icon}</div>
                <div className="conflict-main">
                  <div className="conflict-top">
                    <strong>{meta.label}</strong>
                    <time>{formatDateTime(record.timestamp)}</time>
                  </div>
                  <div className="conflict-path" title={record.path}>{record.path}</div>
                  <div className="conflict-sub">
                    <span>{record.taskName}</span>
                    <span className="sep">·</span>
                    <span className="backup-path" title={record.backupPath}>
                      备份：{record.backupPath}
                    </span>
                  </div>
                </div>
                <div className="conflict-actions">
                  <button
                    className="btn btn-secondary btn-small"
                    onClick={() => openBackup(record.backupPath)}
                  >
                    <ExternalLink size={14} /> 打开备份
                  </button>
                  <button
                    className="icon-btn danger"
                    title="移除记录"
                    onClick={() => removeRecord(record.id)}
                  >
                    <Trash2 size={16} />
                  </button>
                </div>
              </article>
            );
          })}
        </div>
      )}
    </div>
  );
}
