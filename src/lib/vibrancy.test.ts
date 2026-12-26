// @vitest-environment jsdom
// src/lib/vibrancy.test.ts
/** 窗口玻璃入口守护(spec 2026-09-13 §3.3/§7):platform 前置、开/关 effects 调用、失败回滚 dataset */
import { describe, expect, it, vi, beforeEach } from "vitest";

const { setEffects, clearEffects, isMacRef } = vi.hoisted(() => ({
  setEffects: vi.fn().mockResolvedValue(undefined),
  clearEffects: vi.fn().mockResolvedValue(undefined),
  isMacRef: { current: true },
}));

vi.mock("@tauri-apps/api/window", () => ({
  Effect: { Sidebar: "sidebar", UnderWindowBackground: "underWindowBackground", FullScreenUI: "fullScreenUI" },
  EffectState: { FollowsWindowActiveState: "followsWindowActiveState" },
  getCurrentWindow: () => ({ setEffects, clearEffects }),
}));
vi.mock("$lib/platform", () => ({
  isDesktop: true,
  get isMac() {
    return isMacRef.current;
  },
}));

import { applyVibrancy, VIBRANCY_MATERIAL } from "./vibrancy";

beforeEach(() => {
  isMacRef.current = true;
  setEffects.mockResolvedValue(undefined);
  clearEffects.mockResolvedValue(undefined);
  delete document.documentElement.dataset.vibrancy;
});

describe("applyVibrancy", () => {
  it("非 mac 桌面 no-op 返回 false,不碰 effects", async () => {
    isMacRef.current = false;
    expect(await applyVibrancy(true)).toBe(false);
    expect(setEffects).not.toHaveBeenCalled();
    expect(clearEffects).not.toHaveBeenCalled();
  });

  it("开:setEffects(fullScreenUI + followsWindowActiveState) 成功后置 data-vibrancy", async () => {
    expect(await applyVibrancy(true)).toBe(true);
    expect(setEffects).toHaveBeenCalledWith({
      effects: ["fullScreenUI"],
      state: "followsWindowActiveState",
    });
    expect(document.documentElement.dataset.vibrancy).toBe("on");
  });

  it("关:clearEffects 成功后摘 data-vibrancy", async () => {
    document.documentElement.dataset.vibrancy = "on";
    expect(await applyVibrancy(false)).toBe(true);
    expect(clearEffects).toHaveBeenCalled();
    expect(document.documentElement.dataset.vibrancy).toBeUndefined();
  });

  it("setEffects 抛错:返回 false 且不置 dataset", async () => {
    setEffects.mockRejectedValueOnce(new Error("boom"));
    expect(await applyVibrancy(true)).toBe(false);
    expect(document.documentElement.dataset.vibrancy).toBeUndefined();
  });

  it("clearEffects 抛错:返回 false 且回滚已存在的 dataset", async () => {
    document.documentElement.dataset.vibrancy = "on";
    clearEffects.mockRejectedValueOnce(new Error("boom"));
    expect(await applyVibrancy(false)).toBe(false);
    expect(document.documentElement.dataset.vibrancy).toBeUndefined();
  });

  it("材质常量 = fullScreenUI(2026-09-14 spike 定案 C>B>A;只改 vibrancy.ts 一处)", () => {
    expect(VIBRANCY_MATERIAL).toBe("fullScreenUI");
  });
});
