// @vitest-environment jsdom
import "@testing-library/svelte/vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Settings } from "$lib/types";
import SecurityPanel from "./SecurityPanel.svelte";

const mocks = vi.hoisted(() => {
  const names = [
    "setSettings", "changeMasterPassword", "verifyMasterPassword",
    "recoveryRemaining", "recoveryClear", "generateRecoveryCodes",
    "helloEnabled", "helloSetup", "helloDisable", "helloVerify", "helloConfirmSupported",
  ];
  const api: Record<string, ReturnType<typeof vi.fn>> = {};
  for (const n of names) api[n] = vi.fn();
  return api;
});
vi.mock("$lib/api", () => ({ api: mocks }));
vi.mock("$lib/clipboard", () => ({ writeClipboard: vi.fn() }));
vi.mock("$lib/platform", () => ({ isMobile: false }));

vi.hoisted(() => {
  window.matchMedia = () => ({
    matches: false, media: "", onchange: null,
    addListener: vi.fn(), removeListener: vi.fn(),
    addEventListener: vi.fn(), removeEventListener: vi.fn(), dispatchEvent: vi.fn(),
  });
  Element.prototype.animate = (() => ({
    finished: Promise.resolve(), cancel() {}, commitStyles() {},
  })) as unknown as typeof Element.prototype.animate;
});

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
  return render(SecurityPanel, { settings: { ...baseSettings } });
}

const CHANGE_LABELS = ["当前主密码", "新主密码（≥8 位）", "确认新主密码"];

beforeEach(() => {
  for (const fn of Object.values(mocks)) fn.mockReset();
  mocks.recoveryRemaining.mockResolvedValue(0);
  mocks.helloConfirmSupported.mockResolvedValue(true);
  mocks.helloEnabled.mockResolvedValue(false);
});

describe("SecurityPanel 改主密码（V16）", () => {
  it("requires current password before invoking backend", async () => {
    renderPanel();
    const inputs = CHANGE_LABELS.map((l) => screen.getByLabelText(l));
    await fireEvent.input(inputs[1], { target: { value: "NewMaster-9a" } });
    await fireEvent.input(inputs[2], { target: { value: "NewMaster-9a" } });
    await fireEvent.click(screen.getByRole("button", { name: "修改主密码" }));
    expect(await screen.findByText("请输入当前主密码")).toBeTruthy();
    expect(mocks.changeMasterPassword).not.toHaveBeenCalled();
  });

  it("sends current and new password to backend and clears them on success", async () => {
    mocks.changeMasterPassword.mockResolvedValue(undefined);
    renderPanel();
    const inputs = CHANGE_LABELS.map((l) => screen.getByLabelText(l));
    await fireEvent.input(inputs[0], { target: { value: "OldMaster-1a" } });
    await fireEvent.input(inputs[1], { target: { value: "NewMaster-9a" } });
    await fireEvent.input(inputs[2], { target: { value: "NewMaster-9a" } });
    await fireEvent.click(screen.getByRole("button", { name: "修改主密码" }));
    await waitFor(() => expect(mocks.changeMasterPassword).toHaveBeenCalledWith("OldMaster-1a", "NewMaster-9a", null));
    expect(await screen.findByText(/主密码已修改/)).toBeTruthy();
    for (const input of inputs) {
      expect((input as HTMLInputElement).value).toBe("");
    }
  });

  it("surfaces backend rejection (wrong current password) as message", async () => {
    mocks.changeMasterPassword.mockRejectedValue("当前主密码不正确");
    renderPanel();
    const inputs = CHANGE_LABELS.map((l) => screen.getByLabelText(l));
    await fireEvent.input(inputs[0], { target: { value: "wrong" } });
    await fireEvent.input(inputs[1], { target: { value: "NewMaster-9a" } });
    await fireEvent.input(inputs[2], { target: { value: "NewMaster-9a" } });
    await fireEvent.click(screen.getByRole("button", { name: "修改主密码" }));
    expect(await screen.findByText("当前主密码不正确")).toBeTruthy();
  });
});

describe("SecurityPanel 显示密码需确认（V36）", () => {
  it("disables the hello_confirm toggle and explains when the device lacks biometrics", async () => {
    mocks.helloConfirmSupported.mockResolvedValue(false);
    renderPanel();
    const toggle = await screen.findByRole("checkbox", { name: /显示密码需确认/ });
    await waitFor(() => expect((toggle as HTMLInputElement).disabled).toBe(true));
    expect(screen.getByText(/此设备不支持生物验证/)).toBeTruthy();
    await fireEvent.click(toggle);
    expect(mocks.setSettings).not.toHaveBeenCalled();
  });
});
