/** 失败状态：error 为终态错误，retrying 为失败后排队自动重试。 */
export function isFailedState(state?: string): boolean {
  return state === "error" || state === "retrying";
}

export function formatClock(timestamp: number): string {
  return new Date(timestamp).toLocaleTimeString("zh-CN", {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hour12: false,
  });
}

export function formatDateTime(timestamp: number): string {
  return new Date(timestamp).toLocaleString("zh-CN", {
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    hour12: false,
  });
}

export function timeAgo(timestamp: number | null | undefined): string {
  if (!timestamp) return "从未";
  const seconds = Math.max(0, Math.floor((Date.now() - timestamp) / 1000));
  if (seconds < 10) return "刚刚";
  if (seconds < 60) return `${seconds} 秒前`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes} 分钟前`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours} 小时前`;
  const days = Math.floor(hours / 24);
  if (days < 30) return `${days} 天前`;
  return formatDateTime(timestamp);
}

export function formatBytes(bytes: number): string {
  if (!bytes || !Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let index = 0;
  while (value >= 1024 && index < units.length - 1) {
    value /= 1024;
    index += 1;
  }
  const text = index === 0 || value >= 100 ? Math.round(value).toString() : value.toFixed(1);
  return `${text} ${units[index]}`;
}

export function formatSpeed(bps: number): string {
  if (!bps || !Number.isFinite(bps) || bps < 1) return "0 B/s";
  return `${formatBytes(bps)}/s`;
}

/** 当前同步文件：相对路径可能很长，界面只留最后两级，完整路径放在 title 里。 */
export function currentFileLabel(path: string): string {
  if (!path) return "";
  const parts = path.split(/[\\/]/).filter(Boolean);
  if (parts.length <= 2) return path;
  return `…/${parts.slice(-2).join("/")}`;
}

export function shortPath(path: string): string {
  if (!path) return "未选择";
  const parts = path.split(/[\\/]/).filter(Boolean);
  if (parts.length <= 3) return path;
  return `…/${parts.slice(-2).join("/")}`;
}

export function scheduleLabel(
  schedule: { kind: string; minutes: number; time: string } | null,
): string {
  if (!schedule || schedule.kind === "realtime") return "实时";
  return schedule.kind === "daily"
    ? `每天 ${schedule.time}`
    : `每 ${schedule.minutes} 分钟`;
}
