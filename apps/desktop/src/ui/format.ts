// Shared presentation formatters (locale-aware relative timestamps, etc.).

/** Formats a Unix timestamp (seconds) as a concise relative time string (`tabular-nums` friendly). */
export function formatRelativeTime(
  unixSecs: number | null | undefined,
  loc: "zh-CN" | "en",
  nowSecs: number = Math.floor(Date.now() / 1000),
): string {
  if (unixSecs == null || !Number.isFinite(unixSecs) || unixSecs <= 0) return "";
  const rawDiff = nowSecs - unixSecs;
  if (rawDiff < -60) {
    const d = new Date(unixSecs * 1000);
    const y = d.getFullYear();
    const m = String(d.getMonth() + 1).padStart(2, "0");
    const day = String(d.getDate()).padStart(2, "0");
    const nowYear = new Date(nowSecs * 1000).getFullYear();
    return y === nowYear ? `${m}-${day}` : `${y}-${m}-${day}`;
  }
  const diff = Math.max(0, rawDiff);
  const zh = loc === "zh-CN";
  if (diff < 60) return zh ? "刚刚" : "Just now";
  const mins = Math.floor(diff / 60);
  if (mins < 60) return zh ? `${mins} 分钟前` : `${mins}m ago`;
  const hours = Math.floor(mins / 60);
  if (hours < 24) return zh ? `${hours} 小时前` : `${hours}h ago`;
  const days = Math.floor(hours / 24);
  if (days < 7) return zh ? `${days} 天前` : `${days}d ago`;
  const d = new Date(unixSecs * 1000);
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  const nowYear = new Date(nowSecs * 1000).getFullYear();
  return y === nowYear ? `${m}-${day}` : `${y}-${m}-${day}`;
}
