import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  ArrowLeftRight,
  ArrowRight,
  Check,
  Clock3,
  FolderOpen,
  Info,
  LoaderCircle,
  PlugZap,
  RefreshCw,
  X,
  Zap,
} from "lucide-react";
import { api } from "../lib/api";
import type { ScheduleConfig, SyncTask } from "../types";
import { Toggle } from "./ui";

interface Props {
  task: SyncTask | null;
  onClose: () => void;
  onSaved: (tasks: SyncTask[]) => void;
  onNotify: (message: string, tone?: "info" | "success" | "error") => void;
}

function blankTask(): SyncTask {
  return {
    id: crypto.randomUUID(),
    name: "",
    localPath: "",
    remoteUrl: "https://nas.example.com:5006/webdav",
    remotePath: "Sync",
    username: "",
    password: "",
    direction: "oneWay",
    schedule: { kind: "realtime", minutes: 5, time: "02:00" },
    exclude: [],
    syncDeletions: false,
    acceptInvalidCerts: false,
    enabled: true,
    createdAt: Date.now(),
  };
}

export function TaskEditor({ task, onClose, onSaved, onNotify }: Props) {
  const [form, setForm] = useState<SyncTask>(() =>
    task ? { ...task, schedule: task.schedule ? { ...task.schedule } : null } : blankTask(),
  );
  const [testing, setTesting] = useState(false);
  const [testResult, setTestResult] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const update = <K extends keyof SyncTask>(key: K, value: SyncTask[K]) => {
    setForm((current) => ({ ...current, [key]: value }));
    setTestResult(null);
  };

  const schedule: ScheduleConfig = form.schedule ?? {
    kind: "realtime",
    minutes: 5,
    time: "02:00",
  };
  const updateSchedule = (patch: Partial<ScheduleConfig>) => {
    update("schedule", { ...schedule, ...patch });
  };

  const pickFolder = async () => {
    try {
      const selected = await open({
        directory: true,
        multiple: false,
        title: "选择要同步的本地文件夹",
      });
      if (typeof selected === "string") {
        update("localPath", selected);
        if (!form.name.trim()) {
          const name = selected.split(/[\\/]/).filter(Boolean).pop() ?? "同步任务";
          update("name", name);
        }
      }
    } catch (error) {
      onNotify(`选择文件夹失败：${String(error)}`, "error");
    }
  };

  const test = async () => {
    setTesting(true);
    setTestResult(null);
    try {
      const count = await api.testConnection({
        localPath: form.localPath,
        remoteUrl: form.remoteUrl,
        remotePath: form.remotePath,
        username: form.username,
        password: form.password,
        acceptInvalidCerts: form.acceptInvalidCerts,
      });
      setTestResult(`连接成功，远端根目录 ${count} 个项目`);
    } catch (error) {
      setTestResult(`连接失败：${String(error)}`);
    } finally {
      setTesting(false);
    }
  };

  const save = async () => {
    if (!form.name.trim() || !form.localPath.trim() || !form.remoteUrl.trim()) {
      onNotify("请填写任务名称、本地文件夹与 WebDAV 地址", "error");
      return;
    }
    setSaving(true);
    try {
      const nextTasks = await api.saveTask(form);
      onSaved(nextTasks);
      onNotify(task ? "任务已更新" : "任务已创建", "success");
    } catch (error) {
      onNotify(`保存失败：${String(error)}`, "error");
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="modal-backdrop" onMouseDown={onClose}>
      <div className="modal" onMouseDown={(event) => event.stopPropagation()}>
        <header className="modal-head">
          <div>
            <span className="eyebrow">{task ? "编辑任务" : "新建任务"}</span>
            <h2>{task ? task.name : "连接本地文件夹与 NAS"}</h2>
          </div>
          <button className="icon-btn" onClick={onClose} title="关闭">
            <X size={18} />
          </button>
        </header>

        <div className="modal-body">
          <div className="form-section">
            <h3>基本信息</h3>
            <label className="field">
              <span>任务名称</span>
              <input
                value={form.name}
                placeholder="例如：照片备份"
                onChange={(event) => update("name", event.target.value)}
              />
            </label>
          </div>

          <div className="form-section">
            <h3>同步方向</h3>
            <div className="mode-grid">
              <button
                className={`mode-option ${form.direction === "oneWay" ? "selected" : ""}`}
                onClick={() => update("direction", "oneWay")}
              >
                <span className="mode-icon"><ArrowRight size={18} /></span>
                <strong>单向同步</strong>
                <small>本地 → NAS，NAS 上的新文件不会下载到本地</small>
              </button>
              <button
                className={`mode-option ${form.direction === "twoWay" ? "selected" : ""}`}
                onClick={() => update("direction", "twoWay")}
              >
                <span className="mode-icon"><ArrowLeftRight size={18} /></span>
                <strong>双向同步</strong>
                <small>两端互相同步，以较新的一方为准</small>
              </button>
            </div>
          </div>

          <div className="form-section">
            <h3>路径与连接</h3>
            <label className="field">
              <span>本地文件夹</span>
              <div className="input-with-button">
                <input
                  value={form.localPath}
                  placeholder="选择要同步的本地目录"
                  readOnly
                  onClick={pickFolder}
                />
                <button className="btn btn-secondary" onClick={pickFolder}>
                  <FolderOpen size={15} /> 选择
                </button>
              </div>
            </label>
            <div className="field-row">
              <label className="field">
                <span>WebDAV 地址</span>
                <input
                  value={form.remoteUrl}
                  placeholder="https://nas.example.com:5006/webdav"
                  onChange={(event) => update("remoteUrl", event.target.value)}
                />
              </label>
              <label className="field field-sm">
                <span>远端目录</span>
                <input
                  value={form.remotePath}
                  placeholder="Sync/Photos"
                  onChange={(event) => update("remotePath", event.target.value)}
                />
              </label>
            </div>
            <div className="field-row">
              <label className="field">
                <span>用户名</span>
                <input
                  value={form.username}
                  autoComplete="off"
                  onChange={(event) => update("username", event.target.value)}
                />
              </label>
              <label className="field">
                <span>密码</span>
                <input
                  type="password"
                  value={form.password}
                  autoComplete="new-password"
                  onChange={(event) => update("password", event.target.value)}
                />
              </label>
            </div>
            <div className="test-row">
              <button className="btn btn-secondary" onClick={test} disabled={testing}>
                {testing ? <LoaderCircle size={15} className="spin" /> : <PlugZap size={15} />}
                测试连接
              </button>
              {testResult && (
                <span className={`test-result ${testResult.startsWith("连接成功") ? "ok" : "bad"}`}>
                  {testResult.startsWith("连接成功") ? <Check size={14} /> : <Info size={14} />}
                  {testResult}
                </span>
              )}
            </div>
            <div className="switch-row">
              <div>
                <strong>允许自签名证书</strong>
                <small>NAS 使用自签 HTTPS 证书时开启</small>
              </div>
              <Toggle
                checked={form.acceptInvalidCerts}
                onChange={(value) => update("acceptInvalidCerts", value)}
              />
            </div>
          </div>

          <div className="form-section">
            <h3>同步时机</h3>
            <div className="segmented">
              <button
                className={schedule.kind === "realtime" ? "active" : ""}
                onClick={() => updateSchedule({ kind: "realtime" })}
              >
                <Zap size={14} /> 实时
              </button>
              <button
                className={schedule.kind === "interval" ? "active" : ""}
                onClick={() => updateSchedule({ kind: "interval" })}
              >
                <RefreshCw size={14} /> 每 N 分钟
              </button>
              <button
                className={schedule.kind === "daily" ? "active" : ""}
                onClick={() => updateSchedule({ kind: "daily" })}
              >
                <Clock3 size={14} /> 每天固定时间
              </button>
            </div>

            {schedule.kind === "interval" && (
              <>
                <label className="field field-sm">
                  <span>每隔多少分钟同步一次</span>
                  <input
                    type="number"
                    min={1}
                    max={10080}
                    value={schedule.minutes}
                    onChange={(event) =>
                      updateSchedule({
                        minutes: Math.max(1, Number(event.target.value) || 1),
                      })
                    }
                  />
                </label>
                <div className="preset-row">
                  {[5, 15, 30, 60].map((minutes) => (
                    <button
                      key={minutes}
                      className={schedule.minutes === minutes ? "active" : ""}
                      onClick={() => updateSchedule({ minutes })}
                    >
                      每 {minutes} 分钟
                    </button>
                  ))}
                </div>
              </>
            )}

            {schedule.kind === "daily" && (
              <label className="field field-sm">
                <span>执行时间（24 小时制）</span>
                <input
                  type="time"
                  value={schedule.time}
                  onChange={(event) => updateSchedule({ time: event.target.value })}
                />
              </label>
            )}

            {schedule.kind === "realtime" && (
              <div className="notice">
                <Info size={15} />
                {form.direction === "twoWay"
                  ? "本地变化立即同步；同时每 30 秒轮询 NAS，发现远端变化后自动下载。"
                  : "本地文件变化后立即上传；NAS 上的变化不会自动下载到本地。"}
              </div>
            )}
          </div>

          <div className="form-section">
            <h3>高级选项</h3>
            <label className="field">
              <span>额外排除规则（每行一个，支持 * 通配符）</span>
              <textarea
                rows={3}
                value={form.exclude.join("\n")}
                placeholder={"node_modules\n*.log\n*.tmp"}
                onChange={(event) =>
                  update(
                    "exclude",
                    event.target.value.split("\n").map((line) => line.trim()).filter(Boolean),
                  )
                }
              />
              <small>
                已内置忽略 Office 锁文件（~$*）、.DS_Store、._* 等临时文件，无需手动填写
              </small>
            </label>
            <div className="switch-row">
              <div>
                <strong>同步删除操作</strong>
                <small>一端删除文件后，另一端也会删除（删除前自动备份）</small>
              </div>
              <Toggle
                checked={form.syncDeletions}
                onChange={(value) => update("syncDeletions", value)}
              />
            </div>
            <div className="notice">
              <Info size={15} />
              覆盖或删除前，旧文件会自动保存到冲突备份区，可随时恢复。
            </div>
          </div>
        </div>

        <footer className="modal-foot">
          <button className="btn btn-secondary" onClick={onClose}>取消</button>
          <button className="btn btn-primary" onClick={save} disabled={saving}>
            {saving ? <LoaderCircle size={16} className="spin" /> : <Check size={16} />}
            {task ? "保存更改" : "创建任务"}
          </button>
        </footer>
      </div>
    </div>
  );
}
