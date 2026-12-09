import {
  ArrowLeftRight,
  ArrowRight,
  CheckCircle2,
  CloudUpload,
  FolderSync,
  Plus,
  RefreshCw,
  ShieldAlert,
  Zap,
} from "lucide-react";
import { api } from "../lib/api";
import {
  currentFileLabel,
  formatBytes,
  formatClock,
  formatSpeed,
  isFailedState,
  scheduleLabel,
  shortPath,
  timeAgo,
} from "../lib/format";
import type { ConflictRecord, LogEntry, SyncTask, TaskStatus } from "../types";
import { EmptyState, SectionTitle, StatusPill } from "./ui";

interface Props {
  tasks: SyncTask[];
  statuses: Record<string, TaskStatus>;
  logs: LogEntry[];
  conflicts: ConflictRecord[];
  onOpenTasks: () => void;
  onNewTask: () => void;
  onNotify: (message: string, tone?: "info" | "success" | "error") => void;
}

export function Dashboard({
  tasks,
  statuses,
  logs,
  conflicts,
  onOpenTasks,
  onNewTask,
  onNotify,
}: Props) {
  const activeTasks = tasks.filter((task) => task.enabled);
  const errors = activeTasks.filter((task) => isFailedState(statuses[task.id]?.state));
  const syncing = activeTasks.filter((task) => statuses[task.id]?.state === "syncing");
  // 多个任务同时同步时，概览只展示第一个正在处理的文件名。
  const syncingFile = syncing
    .map((task) => statuses[task.id]?.currentFile ?? "")
    .find(Boolean) ?? "";
  const lastSync = activeTasks
    .map((task) => statuses[task.id]?.lastSync ?? 0)
    .reduce((a, b) => Math.max(a, b), 0);
  const todayStart = new Date();
  todayStart.setHours(0, 0, 0, 0);
  const todayRuns = logs.filter(
    (log) =>
      log.level === "success" &&
      log.message.startsWith("同步完成") &&
      log.timestamp >= todayStart.getTime(),
  ).length;

  const progress = syncing.length
    ? syncing.reduce((sum, task) => sum + (statuses[task.id]?.progress ?? 0), 0) /
      syncing.length
    : activeTasks.length
      ? 1
      : 0;
  const totalSpeed = syncing.reduce(
    (sum, task) => sum + (statuses[task.id]?.speedBps ?? 0),
    0,
  );
  const bytesDone = syncing.reduce(
    (sum, task) => sum + (statuses[task.id]?.bytesDone ?? 0),
    0,
  );
  const bytesTotal = syncing.reduce(
    (sum, task) => sum + (statuses[task.id]?.bytesTotal ?? 0),
    0,
  );
  const ring = 2 * Math.PI * 52;

  const syncAll = async () => {
    try {
      await api.syncAll();
      onNotify("已开始同步全部任务");
    } catch (error) {
      onNotify(`启动同步失败：${String(error)}`, "error");
    }
  };

  const syncOne = async (id: string) => {
    try {
      await api.syncNow(id);
      onNotify("已开始同步");
    } catch (error) {
      onNotify(`启动同步失败：${String(error)}`, "error");
    }
  };

  return (
    <div className="view dashboard">
      <SectionTitle
        title="概览"
        subtitle="实时掌握本地与 NAS 之间的同步状态"
        action={
          <button className="btn btn-primary" onClick={syncAll}>
            <RefreshCw size={16} />
            同步全部
          </button>
        }
      />

      <div className="stat-grid">
        <div className="stat-card">
          <div className="stat-icon stat-blue"><FolderSync size={19} /></div>
          <span className="stat-label">活跃任务</span>
          <strong className="stat-value">{activeTasks.length}</strong>
          <span className="stat-hint">共 {tasks.length} 个任务</span>
        </div>
        <div className="stat-card">
          <div className="stat-icon stat-green"><CheckCircle2 size={19} /></div>
          <span className="stat-label">最近同步</span>
          <strong className="stat-value stat-value-text">{timeAgo(lastSync || null)}</strong>
          <span className="stat-hint">{lastSync ? formatClock(lastSync) : "尚未同步"}</span>
        </div>
        <div className="stat-card">
          <div className="stat-icon stat-purple"><Zap size={19} /></div>
          <span className="stat-label">今日同步</span>
          <strong className="stat-value">{todayRuns}</strong>
          <span className="stat-hint">次完整同步</span>
        </div>
        <div className="stat-card">
          <div className="stat-icon stat-orange"><ShieldAlert size={19} /></div>
          <span className="stat-label">冲突备份</span>
          <strong className="stat-value">{conflicts.length}</strong>
          <span className="stat-hint">全部可恢复</span>
        </div>
      </div>

      <div className="hero-grid">
        <section className="hero-card">
          <div className="hero-copy">
            <span className="eyebrow">同步引擎</span>
            <h3>{syncing.length ? "正在同步文件" : errors.length ? "正在自动重试" : "一切就绪"}</h3>
            <p>
              {activeTasks.length === 0
                ? "还没有同步任务，新建一个就能把本地文件夹连到 NAS。"
                : syncing.length
                  ? totalSpeed > 0
                    ? `正在处理 ${syncing.length} 个任务 · 已传输 ${formatBytes(bytesDone)}${
                        bytesTotal ? ` / ${formatBytes(bytesTotal)}` : ""
                      } · 当前 ${formatSpeed(totalSpeed)}${
                        syncingFile ? ` · 正在处理 ${currentFileLabel(syncingFile)}` : ""
                      }`
                    : `正在处理 ${syncing.length} 个任务 · 正在比对本地与 NAS 的文件清单…${
                        syncingFile ? ` 当前 ${currentFileLabel(syncingFile)}` : ""
                      }`
                  : errors.length
                    ? `${errors.length} 个任务同步失败，正在自动重试；若持续失败请检查 WebDAV 地址或凭据。`
                    : "本地文件夹与群晖 NAS 保持同步，你可以放心继续工作。"}
            </p>
            <button className="btn btn-ghost" onClick={onOpenTasks}>
              管理任务 <ArrowRight size={15} />
            </button>
          </div>
          <div className="hero-ring">
            <svg viewBox="0 0 120 120">
              <defs>
                <linearGradient id="ringGradient" x1="0" y1="0" x2="1" y2="1">
                  <stop offset="0%" stopColor="#5e5ce6" />
                  <stop offset="100%" stopColor="#0a84ff" />
                </linearGradient>
              </defs>
              <circle cx="60" cy="60" r="52" className="ring-track" />
              <circle
                cx="60"
                cy="60"
                r="52"
                className="ring-value"
                stroke="url(#ringGradient)"
                strokeDasharray={ring}
                strokeDashoffset={ring * (1 - progress)}
                transform="rotate(-90 60 60)"
              />
            </svg>
            <div className="ring-center">
              {syncing.length ? (
                totalSpeed > 0 ? (
                  <>
                    <strong className="ring-speed">{formatSpeed(totalSpeed)}</strong>
                    <span>当前速率</span>
                  </>
                ) : bytesTotal === 0 ? (
                  <>
                    <strong className="ring-speed">扫描中</strong>
                    <span>比对文件</span>
                  </>
                ) : (
                  <>
                    <strong>{Math.round(progress * 100)}%</strong>
                    <span>同步进度</span>
                  </>
                )
              ) : errors.length ? (
                <>
                  <strong>{errors.length}</strong>
                  <span>等待重试</span>
                </>
              ) : (
                <>
                  <strong>就绪</strong>
                  <span>引擎运行中</span>
                </>
              )}
            </div>
          </div>
        </section>

        <section className="side-card">
          <div className="side-card-head">
            <CloudUpload size={18} />
            <strong>快速操作</strong>
          </div>
          <button className="quick-action" onClick={onNewTask}>
            <span className="quick-icon"><Plus size={17} /></span>
            <span><strong>新建同步任务</strong><small>连接本地文件夹与 NAS</small></span>
            <ArrowRight size={16} />
          </button>
          <button className="quick-action" onClick={syncAll}>
            <span className="quick-icon"><RefreshCw size={17} /></span>
            <span><strong>立即同步全部</strong><small>不影响正在监听的任务</small></span>
            <ArrowRight size={16} />
          </button>
        </section>
      </div>

      <section className="panel">
        <div className="panel-head">
          <div>
            <h3>任务状态</h3>
            <p>实时监听与定时计划由后台引擎持续运行</p>
          </div>
          <button className="link-btn" onClick={onOpenTasks}>查看全部</button>
        </div>

        {tasks.length === 0 ? (
          <EmptyState
            icon={<FolderSync size={28} />}
            title="还没有同步任务"
            description="创建一个任务，把本地文件夹连接到群晖 NAS 的 WebDAV 目录。"
            action={
              <button className="btn btn-primary" onClick={onNewTask}>
                <Plus size={16} /> 创建第一个任务
              </button>
            }
          />
        ) : (
          <div className="task-rows">
            {tasks.slice(0, 5).map((task) => {
              const status = statuses[task.id];
              const isRealtime = task.schedule?.kind === "realtime";
              const isTwoWay = task.direction === "twoWay";
              return (
                <div className="task-row" key={task.id}>
                  <div className={`task-row-icon ${isRealtime ? "live" : "timer"}`}>
                    {isTwoWay ? (
                      <ArrowLeftRight size={17} />
                    ) : isRealtime ? (
                      <Zap size={17} />
                    ) : (
                      <RefreshCw size={17} />
                    )}
                  </div>
                  <div className="task-row-main">
                    <div className="task-row-title">
                      <strong>{task.name}</strong>
                      <StatusPill status={status} enabled={task.enabled} />
                    </div>
                    <div className="task-row-meta">
                      <span>{shortPath(task.localPath)}</span>
                      <span className="arrow">→</span>
                      <span>{shortPath(task.remoteUrl + "/" + task.remotePath)}</span>
                    </div>
                    {status?.state === "syncing" && status.currentFile ? (
                      <div className="current-file-line" title={status.currentFile}>
                        正在同步：{currentFileLabel(status.currentFile)}
                      </div>
                    ) : null}
                    {isFailedState(status?.state) && status.lastError ? (
                      <div className="task-row-error">{status.lastError}</div>
                    ) : null}
                  </div>
                  <div className="task-row-side">
                    <span className="task-row-time">
                      {`${isTwoWay ? "双向" : "单向"} · ${scheduleLabel(task.schedule)}`}
                    </span>
                    <span className="task-row-sub">
                      {status?.state === "syncing"
                        ? `${formatSpeed(status.speedBps ?? 0)} · ${Math.round(
                            (status.progress ?? 0) * 100,
                          )}%`
                        : timeAgo(status?.lastSync)}
                    </span>
                  </div>
                  <button
                    className="icon-btn"
                    title="立即同步"
                    disabled={!task.enabled}
                    onClick={() => syncOne(task.id)}
                  >
                    <RefreshCw size={16} />
                  </button>
                </div>
              );
            })}
          </div>
        )}
      </section>

      {logs.length > 0 && (
        <section className="panel">
          <div className="panel-head">
            <div>
              <h3>最近动态</h3>
              <p>仅显示最近 5 条记录</p>
            </div>
          </div>
          <div className="mini-log-list">
            {logs.slice(0, 5).map((log) => (
              <div className="mini-log" key={log.id}>
                <span className={`log-dot log-${log.level}`} />
                <span className="mini-log-task">{log.taskName}</span>
                <span className="mini-log-msg">{log.message}</span>
                {log.detail && <span className="mini-log-detail">{log.detail}</span>}
                <time>{formatClock(log.timestamp)}</time>
              </div>
            ))}
          </div>
        </section>
      )}
    </div>
  );
}
