// src/lib/components/settings/AppearancePanel.test.ts
// @vitest-environment jsdom
import "@testing-library/svelte/vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Settings } from "$lib/types";
import AppearancePanel from "./AppearancePanel.svelte";

const { applyVibrancy, isMacRef } = vi.hoisted(() => {
  // matchMedia 桩(AppearancePanel 的 MediaQuery 挂载即用;照 Settings.test.ts 形态)
  window.matchMedia = () => ({
    matches: false, media: "", onchange: null,
    addListener: vi.fn(), removeListener: vi.fn(),
    addEventListener: vi.fn(), removeEventListener: vi.fn(), dispatchEvent: vi.fn(),
  });
  return { applyVibrancy: vi.fn(), isMacRef: { current: true } };
});
vi.mock("$lib/vibrancy", () => ({ applyVibrancy }));
vi.mock("$lib/platform", () => ({
  isDesktop: true,
  get isMac() {
    return isMacRef.current;
  },
}));

const baseSettings: Settings = {
  theme: "midnight",
  auto_lock_minutes: 10,
  clipboard_clear_seconds: 30,
  categories: [],
  password_rotation_days: 90,
  compact_list: false,
  hello_confirm: false,
  mfa_enabled: false,
  privacy_blur: false,
  proxy_url: "",
  capture_protect: true,
  clipboard_protect: false,
  blur_lock_seconds: 30,
  appearance_mode: "system",
  window_vibrancy: false,
};

let onchange: ReturnType<typeof vi.fn<(next: Settings) => Promise<void>>>;

function renderPanel(overrides: Partial<Settings> = {}) {
  onchange = vi.fn<(next: Settings) => Promise<void>>().mockResolvedValue(undefined);
  return render(AppearancePanel, {
    settings: { ...baseSettings, ...overrides },
    onAppearanceChange: onchange,
  });
}

beforeEach(() => {
  applyVibrancy.mockReset();
  isMacRef.current = true;
});

describe("AppearancePanel 窗口玻璃开关", () => {
  it("macOS 桌面渲染开关;切换成功 = applyVibrancy + onAppearanceChange(true)", async () => {
    applyVibrancy.mockResolvedValue(true);
    renderPanel();
    const box = screen.getByRole("checkbox", { name: /窗口玻璃/ }) as HTMLInputElement;
    expect(box.checked).toBe(false);
    await fireEvent.click(box);
    await waitFor(() => expect(applyVibrancy).toHaveBeenCalledWith(true));
    await waitFor(() =>
      expect(onchange).toHaveBeenCalledWith({ ...baseSettings, window_vibrancy: true }),
    );
  });

  it("非 macOS 不渲染开关", async () => {
    isMacRef.current = false;
    renderPanel();
    expect(screen.queryByRole("checkbox", { name: /窗口玻璃/ })).toBeNull();
  });

  it("applyVibrancy 失败(false):不持久化、显示错误、checkbox 显式回滚", async () => {
    applyVibrancy.mockResolvedValue(false);
    renderPanel({ window_vibrancy: false });
    const box = screen.getByRole("checkbox", { name: /窗口玻璃/ }) as HTMLInputElement;
    await fireEvent.click(box);
    await waitFor(() => expect(screen.getByText(/外观保存失败/)).toBeTruthy());
    expect(onchange).not.toHaveBeenCalled();
    expect(box.checked).toBe(false);
  });

  it("持久化失败:applyVibrancy 反向回滚、checkbox 回滚、透传原始错误", async () => {
    applyVibrancy.mockResolvedValue(true); // 首次切换与失败回滚均成功
    renderPanel();
    onchange.mockRejectedValue(new Error("persist boom"));
    const box = screen.getByRole("checkbox", { name: /窗口玻璃/ }) as HTMLInputElement;
    await fireEvent.click(box);
    await waitFor(() => expect(applyVibrancy).toHaveBeenNthCalledWith(2, false));
    await waitFor(() => expect(screen.getByText("外观保存失败：Error: persist boom")).toBeTruthy());
    expect(box.checked).toBe(false);
  });

  it("关闭方向持久化失败:同样反向回滚原生效果并恢复 checkbox", async () => {
    applyVibrancy.mockResolvedValue(true);
    renderPanel({ window_vibrancy: true });
    onchange.mockRejectedValue(new Error("persist boom"));
    const box = screen.getByRole("checkbox", { name: /窗口玻璃/ }) as HTMLInputElement;
    expect(box.checked).toBe(true);
    await fireEvent.click(box);
    await waitFor(() => expect(applyVibrancy).toHaveBeenNthCalledWith(2, true));
    await waitFor(() => expect(screen.getByText("外观保存失败：Error: persist boom")).toBeTruthy());
    expect(box.checked).toBe(true);
  });
});

describe("外观缩略卡（Vault Steel 二轮 settings.md）", () => {
  it("渲染跟随系统/亮色/深色三张缩略卡，当前项 aria-pressed=true 且打勾，点击触发切换", async () => {
    renderPanel({ appearance_mode: "dark" });
    const dark = screen.getByRole("button", { name: "深色" });
    const light = screen.getByRole("button", { name: "亮色" });
    const sys = screen.getByRole("button", { name: "跟随系统" });
    expect(dark.getAttribute("aria-pressed")).toBe("true");
    expect(light.getAttribute("aria-pressed")).toBe("false");
    expect(sys.getAttribute("aria-pressed")).toBe("false");
    expect(dark.querySelector(".appearance-thumb")).not.toBeNull();
    expect(light.querySelector(".appearance-thumb")).not.toBeNull();
    expect(sys.querySelector(".appearance-thumb")).not.toBeNull();
    expect(dark.querySelector(".appearance-check svg")).not.toBeNull();

    await fireEvent.click(light);
    await waitFor(() => expect(onchange).toHaveBeenCalledTimes(1));
    expect(onchange.mock.calls[0][0].appearance_mode).toBe("light");
  });
});
