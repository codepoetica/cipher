import type { PasswordRecord } from "./types";

/** 聚合归组用域名：剥掉最外层子域（归到直接父级）。
    a.com → a.com；c.a.com → a.com；d.c.a.com → c.a.com。
    IPv4 原样返回；无效 URL 返回空串。
    ponytail: 不处理多段后缀（co.uk 等），需要时可换 PSL。 */
export function aggregateDomain(url: string): string {
  try {
    const host = new URL(url.includes("://") ? url : `https://${url}`).hostname;
    const parts = host.split(".");
    if (parts.length === 4 && parts.every((p) => /^\d+$/.test(p))) return host;
    if (parts.length > 2) return parts.slice(1).join(".").toLowerCase();
    return host.toLowerCase();
  } catch {
    return "";
  }
}

/** 历史复用检查：新密码是否与条目历史任一密码相同（返回命中的历史记录） */
export function historyReuse(history: PasswordRecord[], password: string): PasswordRecord | undefined {
  return history.find((h) => h.password === password);
}
