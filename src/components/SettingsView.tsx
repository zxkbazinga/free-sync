import { useEffect, useState } from "react";
import {
  FolderOpen,
  HardDrive,
  Info,
  Laptop,
  Moon,
  Power,
  Settings2,
  Sun,
  Trash2,
} from "lucide-react";
import { api } from "../lib/api";
import { formatBytes } from "../lib/format";
import type { BackupStats, CleanupResult, Settings } from "../types";
import { SectionTitle, Toggle } from "./ui";

interface Props {
  settings: Settings;
  version: string;
  autoStart: boolean;
  onChange: (settings: Settings) => void;
  onAutoStartChange: (enabled: boolean) => void;
  onClearLogs: () => void;
  onCleanupDone: (result: CleanupResult) => void;
  onNotify: (message: string, tone?: "info" | "success" | "error") => void;
}

export function SettingsView({
  settings,
  version,
  autoStart,
  onChange,
  onAutoStartChange,
  onClearLogs,
  onCleanupDone,
  onNotify,
}: Props) {
  const [backupStats, setBackupStats] = useState<BackupStats | null>(null);
  const [cleaning, setCleaning] = useState(false);
  const retentionDays = backupStats?.retentionDays ?? 7;

  const update = <K extends keyof Settings>(key: K, value: Settings[K]) => {
    onChange({ ...settings, [key]: value });
  };

  const loadBackupStats = async () => {
    try {
      setBackupStats(await api.getBackupStats());
    } catch (error) {
      onNotify(`读取备份占用失败：${String(error)}`, "error");
    }
  };

  useEffect(() => {
    // 仅在进入设置页时读取一次；清理完成后会再次主动刷新。
    void loadBackupStats();
  }, []);

  const openBackupDir = async () => {
    if (!backupStats?.root) return;
    if (!backupStats.exists) {
      onNotify("还没有备份文件，目录暂未创建", "info");
      return;
    }
    try {
      await api.revealPath(backupStats.root);
    } catch (error) {
      onNotify(`打开备份目录失败：${String(error)}`, "error");
    }
  };

  const cleanup = async (all: boolean) => {
    if (cleaning) return;
    const count = all
      ? (backupStats?.files ?? 0)
      : (backupStats?.expiredFiles ?? 0);
    const size = all
      ? (backupStats?.bytes ?? 0)
      : (backupStats?.expiredBytes ?? 0);
    if (!count) {
      onNotify(
        all
          ? "当前没有备份文件"
          : `最近 ${retentionDays} 天内没有需要清理的旧备份`,
        "info",
      );
      return;
    }
    const confirmed = window.confirm(
      all
        ? `确定清空全部 ${count} 个备份文件（${formatBytes(size)}）吗？\n磁盘文件将被永久删除，对应的冲突记录也会移除，此操作不可恢复。`
        : `确定清理 ${count} 个 ${retentionDays} 天前的旧备份（${formatBytes(size)}）吗？\n最近 ${retentionDays} 天的备份会保留，删除后不可恢复。`,
    );
    if (!confirmed) return;

    setCleaning(true);
    try {
      const result = await api.cleanupBackups(all);
      onCleanupDone(result);
      await loadBackupStats();
      const parts = [
        `已删除 ${result.deletedFiles} 个文件（${formatBytes(result.deletedBytes)}）`,
      ];
      if (result.removedRecords) {
        parts.push(`移除 ${result.removedRecords} 条失效记录`);
      }
      if (result.failedFiles) {
        parts.push(`${result.failedFiles} 个文件删除失败`);
      }
      onNotify(parts.join("，"), result.failedFiles ? "error" : "success");
    } catch (error) {
      onNotify(`清理失败：${String(error)}`, "error");
    } finally {
      setCleaning(false);
    }
  };

  return (
    <div className="view">
      <SectionTitle title="设置" subtitle="偏好设置会立即保存并生效" />

      <div className="settings-grid">
        <section className="panel settings-panel">
          <h3><Settings2 size={17} /> 外观与行为</h3>
          <div className="setting-row">
            <div>
              <strong>外观主题</strong>
              <small>跟随系统会自动切换亮色与暗色</small>
            </div>
            <div className="segmented segmented-sm">
              <button
                className={settings.theme === "system" ? "active" : ""}
                onClick={() => update("theme", "system")}
              >
                <Laptop size={14} /> 跟随系统
              </button>
              <button
                className={settings.theme === "light" ? "active" : ""}
                onClick={() => update("theme", "light")}
              >
                <Sun size={14} /> 浅色
              </button>
              <button
                className={settings.theme === "dark" ? "active" : ""}
                onClick={() => update("theme", "dark")}
              >
                <Moon size={14} /> 深色
              </button>
            </div>
          </div>
          <div className="setting-row">
            <div>
              <strong><Power size={15} /> 开机自动启动</strong>
              <small>登录后自动在后台运行，无需手动打开</small>
            </div>
            <Toggle checked={autoStart} onChange={onAutoStartChange} />
          </div>
          <div className="setting-row">
            <div>
              <strong>关闭窗口时收进托盘</strong>
              <small>同步继续在后台运行，Dock 图标会隐藏，可从菜单栏恢复</small>
            </div>
            <Toggle
              checked={settings.closeToTray}
              onChange={(value) => update("closeToTray", value)}
            />
          </div>
          <div className="setting-row">
            <div>
              <strong>同步完成提示</strong>
              <small>在应用内显示同步结果通知</small>
            </div>
            <Toggle
              checked={settings.notifications}
              onChange={(value) => update("notifications", value)}
            />
          </div>
        </section>

        <section className="panel settings-panel">
          <h3><Trash2 size={17} /> 记录与存储</h3>
          <div className="setting-row">
            <div>
              <strong>传输记录保留条数</strong>
              <small>超出后自动丢弃最旧的记录</small>
            </div>
            <select
              className="select"
              value={settings.logRetention}
              onChange={(event) => update("logRetention", Number(event.target.value))}
            >
              <option value={100}>100 条</option>
              <option value={500}>500 条</option>
              <option value={2000}>2000 条</option>
              <option value={10000}>10000 条</option>
            </select>
          </div>
          <div className="setting-row">
            <div>
              <strong>清空传输记录</strong>
              <small>不会影响冲突备份与同步任务</small>
            </div>
            <button className="btn btn-secondary btn-small" onClick={onClearLogs}>
              立即清空
            </button>
          </div>
          <div className="notice">
            <Info size={15} />
            配置、同步基线与冲突备份保存在系统应用数据目录中的 FreeSync 文件夹。
          </div>
        </section>

        <section className="panel settings-panel backup-panel">
          <h3><HardDrive size={17} /> 冲突备份</h3>
          <div className="backup-summary">
            <div className="backup-metric">
              <strong>{formatBytes(backupStats?.bytes ?? 0)}</strong>
              <small>本地磁盘占用</small>
            </div>
            <div className="backup-metric">
              <strong>{backupStats?.files ?? 0}</strong>
              <small>备份文件</small>
            </div>
            <div className="backup-metric">
              <strong>{backupStats?.expiredFiles ?? 0}</strong>
              <small>{retentionDays} 天前 · 可清理</small>
            </div>
          </div>
          <button
            className="backup-path"
            onClick={() => void openBackupDir()}
            title={backupStats?.root ?? ""}
          >
            <FolderOpen size={13} />
            <span>{backupStats?.root ?? "正在读取备份目录…"}</span>
          </button>
          <div className="setting-row">
            <div>
              <strong>一键清理（保留 {retentionDays} 天）</strong>
              <small>
                只删除 {retentionDays} 天前的旧备份，最近 {retentionDays} 天始终保留；同时移除指向已删除文件的冲突记录
              </small>
            </div>
            <button
              className="btn btn-secondary btn-small"
              disabled={cleaning || !backupStats?.expiredFiles}
              onClick={() => void cleanup(false)}
            >
              清理旧备份
            </button>
          </div>
          <div className="setting-row">
            <div>
              <strong>清空全部备份</strong>
              <small>删除全部备份文件并清空冲突记录，不可恢复</small>
            </div>
            <button
              className="btn btn-secondary btn-small danger-btn"
              disabled={cleaning || !backupStats?.files}
              onClick={() => void cleanup(true)}
            >
              <Trash2 size={14} /> 全部清空
            </button>
          </div>
          <div className="notice">
            <Info size={15} />
            备份只保存在本机应用数据目录，不占用 NAS 空间，也不会同步到远端。
          </div>
        </section>

        <section className="panel settings-panel about-panel">
          <h3><Info size={17} /> 关于</h3>
          <div className="about-row">
            <div className="about-logo">FS</div>
            <div>
              <strong>FreeSync v{version}</strong>
              <small>基于 Tauri 2 构建 · 支持 macOS / Windows / Linux</small>
            </div>
          </div>
          <p className="about-copy">
            使用 WebDAV 协议与群晖 NAS 通信。方向和时机可独立选择：单向或双向，
            配合实时、每 N 分钟或每天固定时间。双向模式以较新版本为准并保留旧版本备份。
          </p>
        </section>
      </div>
    </div>
  );
}
