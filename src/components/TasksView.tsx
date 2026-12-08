import {
  ArrowLeftRight,
  ArrowRight,
  FolderOpen,
  Pencil,
  Plus,
  RefreshCw,
  Trash2,
  Zap,
} from "lucide-react";
import { api } from "../lib/api";
import { scheduleLabel, shortPath, timeAgo } from "../lib/format";
import type { SyncTask, TaskStatus } from "../types";
import { EmptyState, SectionTitle, StatusPill, Toggle } from "./ui";

interface Props {
  tasks: SyncTask[];
  statuses: Record<string, TaskStatus>;
  onCreate: () => void;
  onEdit: (task: SyncTask) => void;
  onNotify: (message: string, tone?: "info" | "success" | "error") => void;
}

function modeMeta(task: SyncTask) {
  const twoWay = task.direction === "twoWay";
  const realtime = task.schedule?.kind === "realtime";
  return {
    label: `${twoWay ? "双向" : "单向"} · ${scheduleLabel(task.schedule)}`,
    icon: twoWay ? ArrowLeftRight : realtime ? Zap : RefreshCw,
    tone: realtime ? "live" : "timer",
  };
}

export function TasksView({ tasks, statuses, onCreate, onEdit, onNotify }: Props) {
  const remove = async (task: SyncTask) => {
    if (!window.confirm(`确定删除任务「${task.name}」吗？已保存的冲突备份不会被删除。`)) {
      return;
    }
    try {
      await api.deleteTask(task.id);
      onNotify("任务已删除", "success");
    } catch (error) {
      onNotify(`删除失败：${String(error)}`, "error");
    }
  };

  const toggle = async (task: SyncTask, enabled: boolean) => {
    try {
      await api.setTaskEnabled(task.id, enabled);
      onNotify(enabled ? "任务已启用" : "任务已暂停", "success");
    } catch (error) {
      onNotify(`操作失败：${String(error)}`, "error");
    }
  };

  const sync = async (task: SyncTask) => {
    try {
      await api.syncNow(task.id);
      onNotify(`「${task.name}」开始同步`);
    } catch (error) {
      onNotify(`启动同步失败：${String(error)}`, "error");
    }
  };

  return (
    <div className="view">
      <SectionTitle
        title="同步任务"
        subtitle="单向与双向任务可以同时运行，互不干扰"
        action={
          <button className="btn btn-primary" onClick={onCreate}>
            <Plus size={16} /> 新建任务
          </button>
        }
      />

      {tasks.length === 0 ? (
        <div className="panel">
          <EmptyState
            icon={<FolderOpen size={30} />}
            title="从第一个任务开始"
            description="选择本地文件夹，填写群晖 NAS 的 WebDAV 地址，即可建立同步。"
            action={
              <button className="btn btn-primary" onClick={onCreate}>
                <Plus size={16} /> 新建同步任务
              </button>
            }
          />
        </div>
      ) : (
        <div className="task-card-grid">
          {tasks.map((task) => {
            const status = statuses[task.id];
            const meta = modeMeta(task);
            const ModeIcon = meta.icon;
            return (
              <article className={`task-card ${task.enabled ? "" : "is-paused"}`} key={task.id}>
                <header className="task-card-head">
                  <div className={`task-card-icon ${meta.tone}`}>
                    <ModeIcon size={19} />
                  </div>
                  <div className="task-card-title">
                    <strong>{task.name}</strong>
                    <span>{meta.label}</span>
                  </div>
                  <Toggle
                    checked={task.enabled}
                    onChange={(value) => toggle(task, value)}
                    label={`启用 ${task.name}`}
                  />
                </header>

                <div className="task-card-status">
                  <StatusPill status={status} enabled={task.enabled} />
                  <span className="task-card-last">上次同步 {timeAgo(status?.lastSync)}</span>
                </div>

                <div className="path-flow">
                  <div className="path-node">
                    <span className="path-kind">本地</span>
                    <strong title={task.localPath}>{shortPath(task.localPath)}</strong>
                  </div>
                  <ArrowRight size={15} className="path-arrow" />
                  <div className="path-node">
                    <span className="path-kind">WebDAV</span>
                    <strong title={task.remotePath}>
                      {shortPath(task.remoteUrl + "/" + task.remotePath)}
                    </strong>
                  </div>
                </div>

                {status?.state === "error" && status.lastError ? (
                  <div className="task-error-box">{status.lastError}</div>
                ) : null}

                {status?.state === "syncing" ? (
                  <div className="progress-line">
                    <span style={{ width: `${Math.round(status.progress * 100)}%` }} />
                  </div>
                ) : null}

                <footer className="task-card-foot">
                  <span className="task-schedule">
                    {task.schedule?.kind === "realtime"
                      ? "文件变化时立即同步"
                      : scheduleLabel(task.schedule)}
                  </span>
                  <div className="task-actions">
                    <button
                      className="icon-btn"
                      title="立即同步"
                      disabled={!task.enabled}
                      onClick={() => sync(task)}
                    >
                      <RefreshCw size={16} />
                    </button>
                    <button className="icon-btn" title="编辑" onClick={() => onEdit(task)}>
                      <Pencil size={16} />
                    </button>
                    <button className="icon-btn danger" title="删除" onClick={() => remove(task)}>
                      <Trash2 size={16} />
                    </button>
                  </div>
                </footer>
              </article>
            );
          })}
        </div>
      )}
    </div>
  );
}
