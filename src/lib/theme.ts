export const THEMES = ["system", "light", "dark"] as const;
export type Theme = (typeof THEMES)[number];

/** 旧主题变体（Vault Steel §1.3 已移除对应 CSS 块）。仅为持久化旧值保留的兼容类型：
 *  resolveTheme 把它们统一钳制为 dark。旧字段随用户设置在下次保存时自然落盘清除。 */
export const LEGACY_DARK_VARIANTS = ["dark-green", "dark-amber", "warm", "gray"] as const;
export type LegacyTheme = Theme | (typeof LEGACY_DARK_VARIANTS)[number];
export type ResolvedTheme = "light" | "dark";

export const THEME_LABELS: Record<Theme, string> = {
  system: "跟随系统",
  light: "亮色",
  dark: "深色",
};

function media() {
  return window.matchMedia("(prefers-color-scheme: dark)");
}

export function resolveTheme(t: string): ResolvedTheme {
  if (t === "light") return "light";
  if (t === "dark" || (LEGACY_DARK_VARIANTS as readonly string[]).includes(t)) return "dark";
  return media().matches ? "dark" : "light";
}

export function applyTheme(t: string): void {
  document.documentElement.dataset.theme = resolveTheme(t);
}

/** 侧栏主题快捷钮：resolved 为 light 时回 lastDark；否则去 light 并记住当前深色款。
    system 解析为深色时记 dark（旧变体值经 resolveTheme 钳制，不再产生新深色款）。调用方持有并更新 lastDark。 */
export function themeToggleState(
  current: string,
  resolved: string,
  lastDark: string,
): { next: string; lastDark: string } {
  if (resolved === "light") return { next: lastDark, lastDark };
  return { next: "light", lastDark: current === "system" ? "dark" : current };
}
