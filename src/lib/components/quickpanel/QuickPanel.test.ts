// @vitest-environment jsdom
import "@testing-library/svelte/vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { SafeEntry } from "$lib/types";
import QuickPanel from "./QuickPanel.svelte";

const mocks = vi.hoisted(() => ({
  searchEntries: vi.fn(), phishCheck: vi.fn(), copyPassword: vi.fn(), copyTotp: vi.fn(),
  notifyCopied: vi.fn(), touchUsed: vi.fn(),
}));
const opener = vi.hoisted(() => ({ openUrl: vi.fn() }));

vi.mock("$lib/api", () => ({ api: mocks }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: opener.openUrl }));

function safe(id: string, title: string, hasTotp = false): SafeEntry {
  return {
    id, title, username: `${id}@example.com`, url: `https://${id}.example.com`, notes: "",
    entry_type: "login", created_at: 0, updated_at: 0, last_used_at: 0,
    password_changed_at: 0, deleted_at: null, favorite: false, categories: [], custom_fields: [],
    passkeys: [], password_history: [], has_totp: hasTotp,
  };
}

const entries = [safe("a", "GitHub"), safe("b", "GitLab", true)];

beforeEach(() => {
  vi.clearAllMocks();
  mocks.searchEntries.mockResolvedValue(entries);
  mocks.phishCheck.mockResolvedValue(null);
  mocks.copyPassword.mockResolvedValue(undefined);
  mocks.copyTotp.mockResolvedValue("123456");
});

function renderPanel() {
  return render(QuickPanel, { locked: false, clipboardSeconds: 30, onclose: vi.fn() });
}

describe("QuickPanel 复制走后端命令（V47）", () => {
  it("loads masked SafeEntry list via searchEntries, not plaintext listEntries", async () => {
    renderPanel();
    await screen.findByText("GitHub");
    expect(mocks.searchEntries).toHaveBeenCalledWith("");
  });

  it("copies password through backend copy_password command", async () => {
    const onclose = vi.fn();
    render(QuickPanel, { locked: false, clipboardSeconds: 30, onclose });
    await fireEvent.click(await screen.findByText("GitHub"));
    await waitFor(() => expect(mocks.copyPassword).toHaveBeenCalledWith("a", null));
    expect(mocks.notifyCopied).toHaveBeenCalledWith("密码", 30);
    expect(onclose).toHaveBeenCalled();
    expect(opener.openUrl).toHaveBeenCalledWith("https://a.example.com");
  });

  it("keeps panel open when biometric verification is rejected", async () => {
    mocks.copyPassword.mockRejectedValue("验证失败");
    const onclose = vi.fn();
    render(QuickPanel, { locked: false, clipboardSeconds: 30, onclose });
    await fireEvent.click(await screen.findByText("GitHub"));
    await waitFor(() => expect(mocks.copyPassword).toHaveBeenCalled());
    expect(onclose).not.toHaveBeenCalled();
    expect(opener.openUrl).not.toHaveBeenCalled();
    expect(mocks.notifyCopied).not.toHaveBeenCalled();
  });

  it("copies TOTP through backend copy_totp command via Ctrl+Enter", async () => {
    const onclose = vi.fn();
    render(QuickPanel, { locked: false, clipboardSeconds: 30, onclose });
    const input = await screen.findByPlaceholderText(/回车复制密码/);
    await fireEvent.keyDown(input, { key: "ArrowDown" });
    await fireEvent.keyDown(input, { key: "Enter", ctrlKey: true });
    await waitFor(() => expect(mocks.copyTotp).toHaveBeenCalledWith("b"));
    expect(mocks.notifyCopied).toHaveBeenCalledWith("验证码", 30);
    expect(onclose).toHaveBeenCalled();
    expect(mocks.copyPassword).not.toHaveBeenCalled();
  });

  it("shows phish warning and copies only after explicit confirmation", async () => {
    mocks.phishCheck.mockResolvedValue({ entry_id: "a", url: "https://githuh.com", trusted: "github.com", kind: "typo" });
    const onclose = vi.fn();
    render(QuickPanel, { locked: false, clipboardSeconds: 30, onclose });
    await fireEvent.click(await screen.findByText("GitHub"));
    expect(await screen.findByText(/仍要复制密码吗/)).toBeTruthy();
    expect(mocks.copyPassword).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByRole("button", { name: "仍要复制" }));
    await waitFor(() => expect(mocks.copyPassword).toHaveBeenCalledWith("a", null));
    // 仿冒确认路径只复制、不自动打开站点
    expect(opener.openUrl).not.toHaveBeenCalled();
  });

  it("锁定态背景为字形场", () => {
    render(QuickPanel, { locked: true, clipboardSeconds: 30, onclose: vi.fn() });
    expect(document.querySelector(".quick-locked .glyph-field")).toBeTruthy();
  });
});
