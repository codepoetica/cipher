// @vitest-environment jsdom
import "@testing-library/svelte/vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { writeClipboard } from "$lib/clipboard";
import PetPanel from "./PetPanel.svelte";
import type { Settings } from "$lib/types";

const mocks = vi.hoisted(() => ({
  isUnlocked: vi.fn(),
  generatePassword: vi.fn(),
  notifyCopied: vi.fn(),
}));
vi.mock("$lib/api", () => ({ api: mocks }));
vi.mock("$lib/clipboard", () => ({ writeClipboard: vi.fn() }));
vi.mock("$lib/pet/pet-store.svelte.ts", () => ({
  petStore: { panelOpen: true, closePanel: vi.fn(), health: null },
}));

const settings = { clipboard_clear_seconds: 30 } as Settings;
const GenPW = "generated-pw";

beforeEach(() => {
  vi.clearAllMocks();
  mocks.generatePassword.mockResolvedValue(GenPW);
});

function renderPanel() {
  const props = {
    settings,
    onOpenHealth: vi.fn(),
    onOpenGenerator: vi.fn(),
    onLockGeneratorOpen: vi.fn(),
    onLock: vi.fn(),
    onUnlock: vi.fn(),
    onQuickGenerate: vi.fn(),
  };
  render(PetPanel, props);
  return props;
}

describe("PetPanel 生成入口解锁分流（2027-01-01 锁定态生成器 spec ②）", () => {
  it("锁定态「密码生成器」走页面级锁定弹窗：onLockGeneratorOpen 触发，原信号链不触发", async () => {
    mocks.isUnlocked.mockResolvedValue(false);
    const p = renderPanel();
    await fireEvent.click(screen.getByRole("button", { name: "密码生成器" }));
    expect(p.onLockGeneratorOpen).toHaveBeenCalledTimes(1);
    expect(p.onOpenGenerator).not.toHaveBeenCalled();
    expect(p.onUnlock).not.toHaveBeenCalled();
  });

  it("解锁态「密码生成器」走原信号链：onUnlock + onOpenGenerator，不触发 onLockGeneratorOpen", async () => {
    mocks.isUnlocked.mockResolvedValue(true);
    const p = renderPanel();
    await fireEvent.click(screen.getByRole("button", { name: "密码生成器" }));
    expect(p.onUnlock).toHaveBeenCalledTimes(1);
    expect(p.onOpenGenerator).toHaveBeenCalledTimes(1);
    expect(p.onLockGeneratorOpen).not.toHaveBeenCalled();
  });

  it("锁定态快速生成：复制+通知，不调 onQuickGenerate", async () => {
    mocks.isUnlocked.mockResolvedValue(false);
    const p = renderPanel();
    await fireEvent.click(screen.getByRole("button", { name: "快速生成密码" }));
    expect(writeClipboard).toHaveBeenCalledWith(GenPW);
    expect(mocks.notifyCopied).toHaveBeenCalled();
    expect(p.onQuickGenerate).not.toHaveBeenCalled();
  });

  it("解锁态快速生成：onQuickGenerate 带生成密码触发", async () => {
    mocks.isUnlocked.mockResolvedValue(true);
    const p = renderPanel();
    await fireEvent.click(screen.getByRole("button", { name: "快速生成密码" }));
    // 回调位于 generatePassword→writeClipboard→isUnlocked 三连 await 之后，fireEvent 的 tick 不足以排空，需 waitFor 轮询
    await waitFor(() => expect(p.onQuickGenerate).toHaveBeenCalledWith(GenPW));
  });
});
