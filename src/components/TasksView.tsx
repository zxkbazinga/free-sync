import { useEffect, useState } from "react";
import {
  ArrowLeftRight,
  ArrowRight,
  FolderOpen,
  LayoutGrid,
  List,
  Pencil,
  Plus,
  RefreshCw,
  Trash2,
  Zap,
} from "lucide-react";
import { api } from "../lib/api";
import {
  currentFileLabel,
  formatBytes,
  formatSpeed,
  isFailedState,
  scheduleLabel,
  shortPath,
  timeAgo,
} from "../lib/format";
import type { SyncTask, TaskStatus } from "../types";
import { EmptyState, SectionTitle, StatusPill, Toggle } from "./ui";

interface Props {
  tasks: SyncTask[];
  statuses: Record<string, TaskStatus>;
  onCreate: () => void;
  onEdit: (task: SyncTask) => void;
  onTasksChange: (tasks: SyncTask[]) => void;
  onNotify: (message: string, tone?: "info" | "success" | "error") => void;
}

type ViewMode = "card" | "list";
const VIEW_KEY = "freesync.taskView";

function modeMeta(task: SyncTask) {
  const twoWay = task.direction === "twoWay";
  const realtime = task.schedule?.kind === "realtime";
  return {
    label: `${twoWay ? "双向" : "单向"} · ${scheduleLabel(task.schedule)}`,
    icon: twoWay ? ArrowLeftRight : realtime ? Zap : RefreshCw,
    tone: realtime ? "live" : "timer",
  };
}

function transferText(status?: TaskStatus) {
  if (status?.state !== "syncing") return null;
  const percent = Math.round((status.progress ?? 0) * 100);
  // 还没有需要传输的文件时，说明在比对两端清单。
  const scanning = !status.bytesTotal && !status.speedBps;
  // 上传只有文件传完才有实测速率，首个大文件期间显示「传输中」而不是 0 B/s。
  const speed = status.speedBps
    ? formatSpeed(status.speedBps)
    : status.bytesTotal
      ? "传输中"
      : formatSpeed(0);
  const done = status.bytesDone ? formatBytes(status.bytesDone) : "";
  const file = status.currentFile ?? "";
  return { percent, speed, done, scanning, file };
}

export function TasksView({
  tasks,
  statuses,
  onCreate,
  onEdit,
  onTasksChange,
  onNotify,
}: Props) {
  const [view, setView] = useState<ViewMode>(() =>
    localStorage.getItem(VIEW_KEY) === "list" ? "list" : "card",
  );
  // 写操作进行中锁住该任务的按钮，避免连点产生竞态。
  const [busyId, setBusyId] = useState<string | null>(null);

  useEffect(() => {
    localStorage.setItem(VIEW_KEY, view);
  }, [view]);

  const remove = async (task: SyncTask) => {
    if (busyId) return;
    if (!window.confirm(`确定删除任务「${task.name}」吗？已保存的冲突备份不会被删除。`)) {
      return;
    }
    setBusyId(task.id);
    try {
      const next = await api.deleteTask(task.id);
      onTasksChange(next);
      onNotify("任务已删除", "success");
    } catch (error) {
      onNotify(`删除失败：${String(error)}`, "error");
    } finally {
      setBusyId(null);
    }
  };

  const toggle = async (task: SyncTask, enabled: boolean) => {
    if (busyId) return;
    setBusyId(task.id);
    try {
      const next = await api.setTaskEnabled(task.id, enabled);
      onTasksChange(next);
      onNotify(enabled ? "任务已启用" : "任务已暂停", "success");
    } catch (error) {
      onNotify(`操作失败：${String(error)}`, "error");
    } finally {
      setBusyId(null);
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
          <div className="section-actions">
            <div className="segmented segmented-sm" role="group" aria-label="展示形式">
              <button
                className={view === "card" ? "active" : ""}
                onClick={() => setView("card")}
                title="卡片视图"
              >
                <LayoutGrid size={14} /> 卡片
              </button>
              <button
                className={view === "list" ? "active" : ""}
                onClick={() => setView("list")}
                title="列表视图"
              >
                <List size={14} /> 列表
              </button>
            </div>
            <button className="btn btn-primary" onClick={onCreate}>
              <Plus size={16} /> 新建任务
            </button>
          </div>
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
      ) : view === "card" ? (
        <div className="task-card-grid">
          {tasks.map((task) => {
            const status = statuses[task.id];
            const meta = modeMeta(task);
            const ModeIcon = meta.icon;
            const transfer = transferText(status);
            const busy = busyId === task.id;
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
                    disabled={busy}
                    label={`启用 ${task.name}`}
                  />
                </header>

                <div className="task-card-status">
                  <StatusPill status={status} enabled={task.enabled} />
                  <span className="task-card-last">
                    {transfer
                      ? transfer.scanning
                        ? "正在比对文件清单…"
                        : `${transfer.speed} · ${transfer.done || `${transfer.percent}%`}`
                      : `上次同步 ${timeAgo(status?.lastSync)}`}
                  </span>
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

                {isFailedState(status?.state) && status.lastError ? (
                  <div className="task-error-box">{status.lastError}</div>
                ) : null}

                {transfer?.file ? (
                  <div className="current-file-line" title={transfer.file}>
                    正在同步：{currentFileLabel(transfer.file)}
                  </div>
                ) : null}

                {transfer ? (
                  <div className="progress-line">
                    <span style={{ width: `${transfer.percent}%` }} />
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
                      disabled={!task.enabled || busy}
                      onClick={() => sync(task)}
                    >
                      <RefreshCw size={16} />
                    </button>
                    <button className="icon-btn" title="编辑" onClick={() => onEdit(task)}>
                      <Pencil size={16} />
                    </button>
                    <button
                      className="icon-btn danger"
                      title="删除"
                      disabled={busy}
                      onClick={() => remove(task)}
                    >
                      <Trash2 size={16} />
                    </button>
                  </div>
                </footer>
              </article>
            );
          })}
        </div>
      ) : (
        <div className="panel task-list">
          <div className="task-list-head">
            <span>任务</span>
            <span>状态</span>
            <span>进度 / 速率</span>
            <span>上次同步</span>
            <span>操作</span>
          </div>
          {tasks.map((task) => {
            const status = statuses[task.id];
            const meta = modeMeta(task);
            const ModeIcon = meta.icon;
            const transfer = transferText(status);
            const busy = busyId === task.id;
            return (
              <div className={`task-list-row ${task.enabled ? "" : "is-paused"}`} key={task.id}>
                <div className="task-list-name">
                  <div className={`task-card-icon ${meta.tone}`}>
                    <ModeIcon size={17} />
                  </div>
                  <div className="task-list-name-text">
                    <strong>{task.name}</strong>
                    <span title={`${task.localPath} → ${task.remoteUrl}/${task.remotePath}`}>
                      {meta.label} · {shortPath(task.localPath)}
                    </span>
                    {transfer?.file ? (
                      <em className="current-file-line" title={transfer.file}>
                        正在同步：{currentFileLabel(transfer.file)}
                      </em>
                    ) : null}
                    {isFailedState(status?.state) && status.lastError ? (
                      <em className="task-list-error" title={status.lastError}>
                        {status.lastError}
                      </em>
                    ) : null}
                  </div>
                </div>
                <div className="task-list-cell">
                  <StatusPill status={status} enabled={task.enabled} />
                </div>
                <div className="task-list-cell task-list-progress">
                  {transfer ? (
                    <>
                      <span className="task-list-rate">
                        {transfer.scanning ? "扫描中" : transfer.speed}
                      </span>
                      <div className="progress-line">
                        <span style={{ width: `${transfer.scanning ? 0 : transfer.percent}%` }} />
                      </div>
                      <small>{transfer.scanning ? "比对文件清单" : transfer.done || `${transfer.percent}%`}</small>
                    </>
                  ) : (
                    <small className="task-list-muted">
                      {isFailedState(status?.state) ? "上次失败" : "—"}
                    </small>
                  )}
                </div>
                <div className="task-list-cell task-list-muted">
                  {timeAgo(status?.lastSync)}
                </div>
                <div className="task-list-actions">
                  <Toggle
                    checked={task.enabled}
                    onChange={(value) => toggle(task, value)}
                    disabled={busy}
                    label={`启用 ${task.name}`}
                  />
                  <button
                    className="icon-btn"
                    title="立即同步"
                    disabled={!task.enabled || busy}
                    onClick={() => sync(task)}
                  >
                    <RefreshCw size={16} />
                  </button>
                  <button className="icon-btn" title="编辑" onClick={() => onEdit(task)}>
                    <Pencil size={16} />
                  </button>
                  <button
                    className="icon-btn danger"
                    title="删除"
                    disabled={busy}
                    onClick={() => remove(task)}
                  >
                    <Trash2 size={16} />
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
