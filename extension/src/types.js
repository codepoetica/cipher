/** 把 NM 响应映射为用户可见连接状态（fail-closed：无法识别的失败按未连接处理） */
export function classifyStatus(resp) {
    if (resp?.ok)
        return "unlocked";
    const err = resp?.error ?? "";
    if (err.includes("已锁定"))
        return "locked";
    return "disconnected";
}
/** 各状态的用户文案与动作（锁定态解锁失败回退提供「解锁并继续」重试，未连接态引导启动桌面应用） */
export const CONN_COPY = {
    unlocked: { label: "已连接 · 已解锁", action: null, hint: null },
    locked: { label: "保险库已锁定", action: "解锁并继续", hint: null },
    disconnected: { label: "未连接密语", action: null, hint: "请启动 Cipher 桌面应用" },
};
/** 从页面 URL 提取域名用于匹配 */
export function extractDomain(url) {
    try {
        return new URL(url).hostname.replace(/^www\./, "");
    }
    catch {
        return "";
    }
}
