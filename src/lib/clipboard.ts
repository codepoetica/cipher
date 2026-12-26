/**
 * 安全写剪贴板：navigator.clipboard.writeText 在文档未聚焦时抛
 * NotAllowedError（QuickPanel 快捷键唤起窗口、窗口失焦、隐私模式等场景）。
 * 三级兜底（原生 → 聚焦重试 → execCommand），永不抛错。
 */
export async function writeClipboard(text: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(text);
    return;
  } catch {
    // 初次失败（通常是 NotAllowedError: Document is not focused）
  }
  // 兜底 1：聚焦窗口后重试（快捷键唤起时文档常未聚焦）
  try {
    window.focus();
    await navigator.clipboard.writeText(text);
    return;
  } catch {
    // 忽略，走下一级
  }
  // 兜底 2：旧式 execCommand（不依赖文档聚焦，仍可用）
  try {
    const ta = document.createElement("textarea");
    ta.value = text;
    ta.style.position = "fixed";
    ta.style.opacity = "0";
    document.body.appendChild(ta);
    ta.select();
    document.execCommand("copy");
    document.body.removeChild(ta);
  } catch {
    // 三级全部失败：静默（不向上抛，避免 Unhandled rejection）
  }
}
