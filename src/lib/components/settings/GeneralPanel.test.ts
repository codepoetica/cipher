// @vitest-environment jsdom
import "@testing-library/svelte/vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Settings } from "$lib/types";
import GeneralPanel from "./GeneralPanel.svelte";

const mocks = vi.hoisted(() => {
  const api: Record<string, ReturnType<typeof vi.fn>> = {};
  for (const n of ["setSettings", "setClipboardProtect"]) api[n] = vi.fn();
  return api;
});
vi.mock("$lib/api", () => ({ api: mocks }));
vi.mock("$lib/platform", () => ({ isMobile: false }));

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
  window_vibrancy: false,
  appearance_mode: "system",
};

function renderPanel() {
  return render(GeneralPanel, { settings: { ...baseSettings } });
}

beforeEach(() => {
  for (const fn of Object.values(mocks)) fn.mockReset();
  mocks.setSettings.mockResolvedValue(undefined);
  mocks.setClipboardProtect.mockResolvedValue(undefined);
});

describe("GeneralPanel 保存设置", () => {
  it("保存按钮将常规+行为字段完整打包给后端（首次 null 令牌）", async () => {
    renderPanel();
    await fireEvent.click(screen.getByRole("button", { name: "保存设置" }));
    await waitFor(() => expect(mocks.setSettings).toHaveBeenCalled());
    const [payload, token] = mocks.setSettings.mock.calls[0];
    expect(payload.auto_lock_minutes).toBe(10);
    expect(payload.clipboard_clear_seconds).toBe(30);
    expect(payload.password_rotation_days).toBe(90);
    expect(payload.compact_list).toBe(false);
    expect(payload.privacy_blur).toBe(false);
    expect(payload.blur_lock_seconds).toBe(30);
    expect(payload.capture_protect).toBe(true);
    expect(payload.clipboard_protect).toBe(false);
    expect(token).toBeNull();
    expect(await screen.findByText("设置已保存")).toBeTruthy();
  });

  it("修改自动锁定后保存反映新值", async () => {
    renderPanel();
    await fireEvent.input(screen.getByLabelText("自动锁定（分钟）"), { target: { value: "5" } });
    await fireEvent.click(screen.getByRole("button", { name: "保存设置" }));
    await waitFor(() => expect(mocks.setSettings.mock.calls[0][0].auto_lock_minutes).toBe(5));
  });
});


it("常规面板开关统一走 .check-row（含宠物生活感），开关轨道数量一致", () => {
  const { container } = renderPanel();
  const switches = container.querySelectorAll(".check-row input[type='checkbox']");
  // 紧凑列表 + 宠物生活感 + 防窥模式（captureProtect 默认 true 勾选态不影响渲染数量）
  expect(switches.length).toBeGreaterThanOrEqual(4);
});
