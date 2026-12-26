// @vitest-environment jsdom
import "@testing-library/svelte/vitest";
import { fireEvent, render, screen } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Settings } from "$lib/types";
import SettingsPanel from "./Settings.svelte";

const mocks = vi.hoisted(() => {
  const names = [
    "getVaultPath", "backupInfo", "recoveryRemaining", "recoveryClear", "generateRecoveryCodes",
    "setSettings", "setClipboardProtect", "changeMasterPassword", "verifyMasterPassword",
    "helloEnabled", "helloSetup", "helloDisable", "helloVerify", "helloConfirmSupported",
    "autostartEnabled", "autostartSet",
    "importCsvFile", "exportCsvFile", "exportJsonFile", "exportHtmlFile",
    "exportEncryptedBackup", "importEncryptedBackup",
    "auditTimeline",
    "offsiteGetConfig", "offsiteSetConfig", "offsiteTest", "offsitePushNow", "offsiteStatus",
    "syncStatus", "syncGetConfig",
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
  return render(SettingsPanel, {
    settings: { ...baseSettings },
    onclose: vi.fn(),
    onlock: vi.fn(),
    onAppearanceChange: vi.fn(),
  });
}

beforeEach(() => {
  for (const fn of Object.values(mocks)) fn.mockReset();
  mocks.getVaultPath.mockResolvedValue("/tmp/vault.enc");
  mocks.backupInfo.mockResolvedValue(["/tmp/backups", 3]);
  mocks.recoveryRemaining.mockResolvedValue(0);
  mocks.helloConfirmSupported.mockResolvedValue(true);
  mocks.helloEnabled.mockResolvedValue(false);
  mocks.setSettings.mockResolvedValue(undefined);
  mocks.setClipboardProtect.mockResolvedValue(undefined);
  mocks.auditTimeline.mockResolvedValue([]);
  mocks.offsiteGetConfig.mockResolvedValue(null);
  mocks.offsiteStatus.mockResolvedValue({ configured: false, last_push_at: 0, last_error: null });
  mocks.syncStatus.mockResolvedValue({ configured: false, phase: "normal", last_sync_at: 0, last_error: null, conflict_flag: false, remote_size: null });
  mocks.syncGetConfig.mockResolvedValue(null);
});

describe("Settings 导航容器", () => {
  it("渲染 6 个分类导航项", () => {
    renderPanel();
    for (const label of ["外观", "常规与行为", "安全", "数据与备份", "系统", "审计"]) {
      expect(screen.getByRole("button", { name: new RegExp(label) })).toBeTruthy();
    }
  });

  it("默认显示「常规与行为」面板", () => {
    renderPanel();
    expect(screen.getByLabelText("自动锁定（分钟）")).toBeTruthy();
  });

  it("点击「安全」导航切换到改主密码面板", async () => {
    renderPanel();
    await fireEvent.click(screen.getByRole("button", { name: /安全/ }));
    expect(await screen.findByLabelText("当前主密码")).toBeTruthy();
  });

  it("点击「数据与备份」导航切换到数据面板", async () => {
    renderPanel();
    await fireEvent.click(screen.getByRole("button", { name: /数据与备份/ }));
    expect(await screen.findByText(/导入/)).toBeTruthy();
  });

  it("底部「立即锁定」触发 onlock", async () => {
    const onlock = vi.fn();
    render(SettingsPanel, {
      settings: { ...baseSettings },
      onclose: vi.fn(),
      onlock,
      onAppearanceChange: vi.fn(),
    });
    await fireEvent.click(screen.getByRole("button", { name: "立即锁定" }));
    expect(onlock).toHaveBeenCalled();
  });
});
