// src/lib/vibrancy.ts
/**
 * 窗口玻璃(spec 2026-09-13 §3.3):macOS 原生 vibrancy,透出桌面。
 * 非 macOS 桌面一律 no-op;任何失败回滚 data-vibrancy 并返回 false(调用方回弹开关),
 * 失败兜底 = 不透明窗口,应用完全可用。本模块是 effects 的前端唯一入口。
 */
import { Effect, EffectState, getCurrentWindow } from "@tauri-apps/api/window";
import { isDesktop, isMac } from "$lib/platform";

/** NSVisualEffectView 材质;真机 spike 对比后定案,只改这一处。
 *  候选:Effect.Sidebar | Effect.UnderWindowBackground | Effect.FullScreenUI */
export const VIBRANCY_MATERIAL: Effect = Effect.FullScreenUI;

export async function applyVibrancy(enabled: boolean): Promise<boolean> {
  if (!isDesktop || !isMac) return false;
  const root = document.documentElement;
  try {
    if (enabled) {
      await getCurrentWindow().setEffects({
        effects: [VIBRANCY_MATERIAL],
        state: EffectState.FollowsWindowActiveState,
      });
      root.dataset.vibrancy = "on";
    } else {
      await getCurrentWindow().clearEffects();
      delete root.dataset.vibrancy;
    }
    return true;
  } catch (error) {
    console.error("applyVibrancy failed", error);
    delete root.dataset.vibrancy;
    return false;
  }
}
