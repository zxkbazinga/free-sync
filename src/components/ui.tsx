import React from "react";
import {
  AlertCircle,
  CheckCircle2,
  Clock3,
  LoaderCircle,
  PauseCircle,
  Radio,
  RotateCw,
} from "lucide-react";
import type { TaskStatus } from "../types";

const STATUS_META: Record<
  string,
  { label: string; icon: React.ReactNode; tone: string }
> = {
  syncing: {
    label: "同步中",
    icon: <LoaderCircle size={13} className="spin" />,
    tone: "blue",
  },
  watching: {
    label: "实时监听",
    icon: <Radio size={13} />,
    tone: "green",
  },
  scheduled: {
    label: "等待计划",
    icon: <Clock3 size={13} />,
    tone: "purple",
  },
  retrying: {
    label: "等待重试",
    icon: <RotateCw size={13} />,
    tone: "orange",
  },
  error: {
    label: "同步出错",
    icon: <AlertCircle size={13} />,
    tone: "red",
  },
  disabled: {
    label: "已暂停",
    icon: <PauseCircle size={13} />,
    tone: "gray",
  },
  idle: {
    label: "空闲",
    icon: <CheckCircle2 size={13} />,
    tone: "gray",
  },
};

export function StatusPill({
  status,
  enabled = true,
}: {
  status?: TaskStatus;
  enabled?: boolean;
}) {
  const state = enabled ? status?.state ?? "idle" : "disabled";
  const meta = STATUS_META[state] ?? STATUS_META.idle;
  return (
    <span className={`status-pill tone-${meta.tone}`}>
      {meta.icon}
      {meta.label}
    </span>
  );
}

export function Toggle({
  checked,
  onChange,
  disabled = false,
  label,
}: {
  checked: boolean;
  onChange: (value: boolean) => void;
  disabled?: boolean;
  label?: string;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      className={`toggle ${checked ? "is-on" : ""}`}
      onClick={() => onChange(!checked)}
    >
      <span className="toggle-knob" />
    </button>
  );
}

export function SectionTitle({
  title,
  subtitle,
  action,
}: {
  title: string;
  subtitle?: string;
  action?: React.ReactNode;
}) {
  return (
    <div className="section-title">
      <div>
        <h2>{title}</h2>
        {subtitle && <p>{subtitle}</p>}
      </div>
      {action}
    </div>
  );
}

export function EmptyState({
  icon,
  title,
  description,
  action,
}: {
  icon: React.ReactNode;
  title: string;
  description: string;
  action?: React.ReactNode;
}) {
  return (
    <div className="empty-state">
      <div className="empty-icon">{icon}</div>
      <h3>{title}</h3>
      <p>{description}</p>
      {action}
    </div>
  );
}

export function Toast({
  message,
  tone = "info",
  onClose,
}: {
  message: string;
  tone?: "info" | "success" | "error";
  onClose: () => void;
}) {
  // onClose 用 ref 保存：同步期间状态事件会高频触发父组件重渲染，
  // 若把它放进依赖数组，计时器会被反复重置，提示条永远不消失。
  const onCloseRef = React.useRef(onClose);
  onCloseRef.current = onClose;
  React.useEffect(() => {
    const timer = window.setTimeout(() => onCloseRef.current(), 3600);
    return () => window.clearTimeout(timer);
  }, [message]);

  return (
    <div className={`toast toast-${tone}`} role="status">
      {tone === "success" ? (
        <CheckCircle2 size={17} />
      ) : tone === "error" ? (
        <AlertCircle size={17} />
      ) : (
        <Radio size={17} />
      )}
      <span>{message}</span>
    </div>
  );
}
