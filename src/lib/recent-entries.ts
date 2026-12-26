import type { SafeEntry } from "$lib/types";

export const RECENT_WINDOW_SECONDS = 7 * 24 * 60 * 60;

export function selectRecentEntries(entries: SafeEntry[], nowSeconds: number, limit = 3): SafeEntry[] {
  return entries
    .filter((entry) => entry.last_used_at > 0 && entry.last_used_at >= nowSeconds - RECENT_WINDOW_SECONDS)
    .sort((a, b) => b.last_used_at - a.last_used_at)
    .slice(0, limit);
}

export function formatRelativeUseTime(timestampSeconds: number, nowSeconds: number): string {
  const seconds = Math.max(0, nowSeconds - timestampSeconds);
  if (seconds < 60) return "刚刚";
  if (seconds < 3600) return `${Math.floor(seconds / 60)} 分钟前`;
  if (seconds < 86400) return `${Math.floor(seconds / 3600)} 小时前`;
  if (seconds < 86400 * 30) return `${Math.floor(seconds / 86400)} 天前`;
  return new Date(timestampSeconds * 1000).toLocaleDateString("zh-CN");
}
