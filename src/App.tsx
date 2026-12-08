import { useCallback, useEffect, useRef, useState } from "react";
import { LoaderCircle } from "lucide-react";
import { ActivityView } from "./components/ActivityView";
import { ConflictsView } from "./components/ConflictsView";
import { Dashboard } from "./components/Dashboard";
import { SettingsView } from "./components/SettingsView";
import { Sidebar } from "./components/Sidebar";
import { TaskEditor } from "./components/TaskEditor";
import { TasksView } from "./components/TasksView";
import { Toast } from "./components/ui";
import { api, events } from "./lib/api";
import type {
  ConflictRecord,
  LogEntry,
  Settings,
  SyncTask,
  TaskStatus,
  ViewKey,
} from "./types";

type ToastTone = "info" | "success" | "error";

const DEFAULT_SETTINGS: Settings = {
  closeToTray: true,
  theme: "system",
  notifications: true,
  logRetention: 500,
};

export default function App() {
  const [view, setView] = useState<ViewKey>("overview");
  const [tasks, setTasks] = useState<SyncTask[]>([]);
  const [statuses, setStatuses] = useState<Record<string, TaskStatus>>({});
  const [logs, setLogs] = useState<LogEntry[]>([]);
  const [conflicts, setConflicts] = useState<ConflictRecord[]>([]);
  const [settings, setSettings] = useState<Settings>(DEFAULT_SETTINGS);
  const [autoStart, setAutoStart] = useState(false);
  const [version, setVersion] = useState("0.1.0");
  const [editor, setEditor] = useState<{ task: SyncTask | null } | null>(null);
  const [toast, setToast] = useState<{
    id: number;
    message: string;
    tone: ToastTone;
  } | null>(null);
  const [loading, setLoading] = useState(true);
  const notificationsRef = useRef(settings.notifications);
  notificationsRef.current = settings.notifications;

  const notify = useCallback((message: string, tone: ToastTone = "info") => {
    setToast({ id: Date.now() + Math.random(), message, tone });
  }, []);

  const refresh = useCallback(async () => {
    try {
      const [
        nextTasks,
        nextStatuses,
        nextLogs,
        nextConflicts,
        nextSettings,
        info,
        nextAutoStart,
      ] = await Promise.all([
        api.listTasks(),
        api.getStatuses(),
        api.getLogs(),
        api.getConflicts(),
        api.getSettings(),
        api.appInfo(),
        api.getAutostart(),
      ]);
      setTasks(nextTasks);
      setStatuses(
        Object.fromEntries(nextStatuses.map((status) => [status.id, status])),
      );
      setLogs(nextLogs);
      setConflicts(nextConflicts);
      setSettings(nextSettings);
      setAutoStart(nextAutoStart);
      setVersion(info.version);
    } catch (error) {
      notify(`加载数据失败：${String(error)}`, "error");
    } finally {
      setLoading(false);
    }
  }, [notify]);

  useEffect(() => {
    void refresh();
    let unlisteners: Array<() => void> = [];
    let disposed = false;

    Promise.all([
      events.onStatus((status) => {
        setStatuses((current) => ({ ...current, [status.id]: status }));
      }),
      events.onLog((log) => {
        setLogs((current) => [log, ...current].slice(0, 2000));
        if (
          notificationsRef.current &&
          log.level === "success" &&
          log.message.startsWith("同步完成")
        ) {
          notify(log.message, "success");
        }
      }),
      events.onConflict((record) => {
        setConflicts((current) => [record, ...current]);
      }),
    ]).then((fns) => {
      if (disposed) {
        fns.forEach((fn) => fn());
      } else {
        unlisteners = fns;
      }
    });

    return () => {
      disposed = true;
      unlisteners.forEach((fn) => fn());
    };
  }, [refresh, notify]);

  useEffect(() => {
    const apply = () => {
      const resolved =
        settings.theme === "system"
          ? window.matchMedia("(prefers-color-scheme: dark)").matches
            ? "dark"
            : "light"
          : settings.theme;
      document.documentElement.dataset.theme = resolved;
    };
    apply();
    const media = window.matchMedia("(prefers-color-scheme: dark)");
    media.addEventListener("change", apply);
    return () => media.removeEventListener("change", apply);
  }, [settings.theme]);

  const changeSettings = async (next: Settings) => {
    setSettings(next);
    try {
      await api.saveSettings(next);
      notify("设置已保存", "success");
    } catch (error) {
      notify(`保存设置失败：${String(error)}`, "error");
    }
  };

  const changeAutoStart = async (enabled: boolean) => {
    setAutoStart(enabled);
    try {
      const actual = await api.setAutostart(enabled);
      setAutoStart(actual);
      notify(enabled ? "已设置开机自动启动" : "已取消开机自动启动", "success");
    } catch (error) {
      setAutoStart(!enabled);
      notify(`设置开机启动失败：${String(error)}`, "error");
    }
  };

  const clearLogs = async () => {
    if (!window.confirm("确定清空传输记录吗？")) return;
    try {
      await api.clearLogs();
      setLogs([]);
      notify("传输记录已清空", "success");
    } catch (error) {
      notify(`清空失败：${String(error)}`, "error");
    }
  };

  if (loading) {
    return (
      <div className="loading-screen">
        <LoaderCircle size={28} className="spin" />
        <span>正在加载 FreeSync…</span>
      </div>
    );
  }

  const errorCount = tasks.filter(
    (task) => task.enabled && statuses[task.id]?.state === "error",
  ).length;

  return (
    <div className="app">
      <div className="drag-region" data-tauri-drag-region="" />
      <Sidebar
        view={view}
        onChange={setView}
        taskCount={tasks.length}
        errorCount={errorCount}
        conflictCount={conflicts.length}
        version={version}
      />
      <main className="main">
        {view === "overview" && (
          <Dashboard
            tasks={tasks}
            statuses={statuses}
            logs={logs}
            conflicts={conflicts}
            onOpenTasks={() => setView("tasks")}
            onNewTask={() => setEditor({ task: null })}
            onNotify={notify}
          />
        )}
        {view === "tasks" && (
          <TasksView
            tasks={tasks}
            statuses={statuses}
            onCreate={() => setEditor({ task: null })}
            onEdit={(task) => setEditor({ task })}
            onNotify={notify}
          />
        )}
        {view === "activity" && <ActivityView logs={logs} onNotify={notify} />}
        {view === "conflicts" && (
          <ConflictsView conflicts={conflicts} onNotify={notify} />
        )}
        {view === "settings" && (
          <SettingsView
            settings={settings}
            version={version}
            autoStart={autoStart}
            onChange={changeSettings}
            onAutoStartChange={changeAutoStart}
            onClearLogs={clearLogs}
          />
        )}
      </main>

      {editor && (
        <TaskEditor
          task={editor.task}
          onClose={() => setEditor(null)}
          onSaved={async () => {
            setEditor(null);
            await refresh();
          }}
          onNotify={notify}
        />
      )}

      {toast && (
        <Toast
          key={toast.id}
          message={toast.message}
          tone={toast.tone}
          onClose={() => setToast(null)}
        />
      )}
    </div>
  );
}
