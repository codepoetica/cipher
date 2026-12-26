export interface ExtEntry {
  id: string;
  title: string;
  username: string;
  url: string;
  category: string;
  /** 非敏感排序字段(spec 2026-09-02 §2);旧桌面端不下发 → undefined */
  favorite?: boolean;
  last_used_at?: number;
}

export interface ExtEntryFull extends ExtEntry {
  password: string;
  notes: string;
  totp_secret: string | null;
}

export interface NmRequest {
  cmd: "status" | "search" | "get" | "save" | "unlock" | "lock" | "appearance";
  query?: string;
  id?: string;
  /** cmd=save 专用：页面 origin（桌面端归一化后裁决更新/新建） */
  host?: string;
  /** cmd=save 专用：表单里的用户名 */
  username?: string;
  /** cmd=save 专用：仅在用户可信点击「保存」时随消息传给桌面端，绝不入 DOM / 存储 */
  password?: string;
}

export interface NmResponse {
  ok: boolean;
  data?: unknown;
  error?: string;
}

/**
 * 用户可见的三态连接状态（popup 与页面内钥匙共用同一文案来源）：
 * unlocked=已连接且已解锁 locked=已连接但锁定 disconnected=桌面应用未连接。
 * socket / 原生消息等实现细节不暴露给用户。
 */
export type ConnState = "unlocked" | "locked" | "disconnected";

/** 把 NM 响应映射为用户可见连接状态（fail-closed：无法识别的失败按未连接处理） */
export function classifyStatus(resp: NmResponse | null | undefined): ConnState {
  if (resp?.ok) return "unlocked";
  const err = resp?.error ?? "";
  if (err.includes("已锁定")) return "locked";
  return "disconnected";
}

/** 各状态的用户文案与动作（锁定态解锁失败回退提供「解锁并继续」重试，未连接态引导启动桌面应用） */
export const CONN_COPY: Record<ConnState, { label: string; action: string | null; hint: string | null }> = {
  unlocked: { label: "已连接 · 已解锁", action: null, hint: null },
  locked: { label: "保险库已锁定", action: "解锁并继续", hint: null },
  disconnected: { label: "未连接密语", action: null, hint: "请启动 Cipher 桌面应用" },
};

export interface StatusData {
  unlocked: boolean;
  count: number;
}

/** 从页面 URL 提取域名用于匹配 */
export function extractDomain(url: string): string {
  try {
    return new URL(url).hostname.replace(/^www\./, "");
  } catch {
    return "";
  }
}