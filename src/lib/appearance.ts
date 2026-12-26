import type { Settings } from "./types";

export const APPEARANCE_MODES = ["system", "light", "dark"] as const;
export type AppearanceMode = (typeof APPEARANCE_MODES)[number];
export type SystemMode = "light" | "dark";

export interface ResolvedAppearance {
  /** 实际生效的明暗（已解析 system；旧主题变体一律按 dark 处理，与 theme.resolveTheme 语义一致） */
  resolvedMode: SystemMode;
}

/** Vault Steel 单一真源（MASTER §11：外观预设包已移除）。
 *  appearance_mode 显式 light/dark 时优先；否则回落 theme——
 *  theme 为旧变体值（dark-green/dark-amber/warm/gray）时钳制为 dark。 */
export function resolveAppearance(settings: Settings, systemMode: SystemMode): ResolvedAppearance {
  const explicit = settings.appearance_mode;
  if (explicit === "light" || explicit === "dark") return { resolvedMode: explicit };
  if (settings.theme === "light") return { resolvedMode: "light" };
  if (settings.theme === "dark") return { resolvedMode: "dark" };
  if (settings.theme === "system" || settings.theme === "") return { resolvedMode: systemMode };
  return { resolvedMode: "dark" };
}

export function selectAppearanceMode(settings: Settings, mode: AppearanceMode): Settings {
  return { ...settings, appearance_mode: mode };
}

/** 是否跟随系统明暗（仅 appearance_mode=system 且 theme 未显式锁定时）。
 *  旧变体 theme 恒为 dark、与系统无关，故不算跟随。 */
export function needsSystemAppearance(settings: Settings): boolean {
  if (settings.appearance_mode !== "system") return false;
  return settings.theme === "system" || settings.theme === "";
}

/** 快捷钮明暗切换：解析当前明暗后写显式对立面（总是落 appearance_mode，不再产生旧变体值）。 */
export function toggleAppearanceLightDark(settings: Settings, systemMode: SystemMode): Settings {
  const current = resolveAppearance(settings, systemMode).resolvedMode;
  return { ...settings, appearance_mode: current === "light" ? "dark" : "light" };
}

export interface AppearanceChangeController<T> {
  change(next: T): Promise<void>;
  invalidate(): void;
  dispose(): void;
}

export interface LatestOperationErrorController {
  run(operation: () => Promise<void>): Promise<void>;
}

/** Reports only failures from the most recently started asynchronous operation. */
export function createLatestOperationErrorController(options: {
  clear: () => void;
  report: (cause: unknown) => void;
}): LatestOperationErrorController {
  let revision = 0;

  return {
    async run(operation: () => Promise<void>): Promise<void> {
      const request = ++revision;
      options.clear();
      try {
        await operation();
      } catch (cause) {
        if (request === revision) options.report(cause);
      }
    },
  };
}

export function createAppearanceChangeController<T>(options: {
  current: () => T;
  update: (value: T) => void;
  apply: (value: T) => void;
  persist: (value: T) => Promise<void>;
}): AppearanceChangeController<T> {
  let revision = 0;
  let disposed = false;

  return {
    async change(next: T): Promise<void> {
      const previous = options.current();
      const request = ++revision;
      options.update(next);
      options.apply(next);
      try {
        await options.persist(next);
      } catch (error) {
        if (!disposed && request === revision) {
          options.update(previous);
          options.apply(previous);
        }
        throw error;
      }
    },
    invalidate(): void {
      revision += 1;
    },
    dispose(): void {
      disposed = true;
      revision += 1;
    },
  };
}

export interface SystemAppearanceWatcher<T> {
  apply(value: T): void;
  dispose(): void;
}

export function createSystemAppearanceWatcher<T>(options: {
  needsSystem: (value: T) => boolean;
  current: () => T;
  apply: (value: T) => void;
  subscribe: (listener: () => void) => () => void;
}): SystemAppearanceWatcher<T> {
  let cleanup: (() => void) | undefined;
  let disposed = false;

  const apply = (value: T): void => {
    if (disposed) return;
    options.apply(value);
    cleanup?.();
    cleanup = undefined;
    if (options.needsSystem(value)) {
      cleanup = options.subscribe(() => apply(options.current()));
    }
  };

  return {
    apply,
    dispose(): void {
      disposed = true;
      cleanup?.();
      cleanup = undefined;
    },
  };
}
