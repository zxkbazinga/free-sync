import { Info, Laptop, Moon, Power, Settings2, Sun, Trash2 } from "lucide-react";
import type { Settings } from "../types";
import { SectionTitle, Toggle } from "./ui";

interface Props {
  settings: Settings;
  version: string;
  autoStart: boolean;
  onChange: (settings: Settings) => void;
  onAutoStartChange: (enabled: boolean) => void;
  onClearLogs: () => void;
}

export function SettingsView({
  settings,
  version,
  autoStart,
  onChange,
  onAutoStartChange,
  onClearLogs,
}: Props) {
  const update = <K extends keyof Settings>(key: K, value: Settings[K]) => {
    onChange({ ...settings, [key]: value });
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
