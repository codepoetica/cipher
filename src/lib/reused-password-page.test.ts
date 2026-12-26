// @vitest-environment jsdom
import "@testing-library/svelte/vitest";
import { fireEvent, render, screen } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Entry, SafeEntry } from "./types";
import ReusedPasswords from "./components/health/ReusedPasswords.svelte";

const mocks = vi.hoisted(() => ({ getEntry: vi.fn() }));
vi.mock("$lib/api", () => ({ api: { getEntry: mocks.getEntry } }));

function safe(id: string, title = id): SafeEntry {
  return {
    id, title, username: `${id}@example.com`, url: `https://${id}.example.com`, notes: "",
    entry_type: "login", created_at: 0, updated_at: 0, last_used_at: 0,
    password_changed_at: 0, deleted_at: null, favorite: false, categories: [], custom_fields: [],
    passkeys: [], password_history: [], has_totp: false,
  };
}

function full(entry: SafeEntry, password: string): Entry {
  return { ...entry, password, totp_secret: null, deleted_at: null, custom_fields: [] };
}

const a = safe("a", "GitHub");
const b = safe("b", "GitLab");
const c = safe("c", "Notion");
const d = safe("d", "Slack");

beforeEach(() => {
  mocks.getEntry.mockReset();
});

describe("ReusedPasswords", () => {
  it("renders every group expanded and masked without loading plaintext", () => {
    render(ReusedPasswords, { groups: [["a", "b"], ["c", "d"]], entries: [a, b, c, d], onOpenEntry: vi.fn() });
    expect(screen.getByText("2 组、涉及 4 个条目")).toBeTruthy();
    expect(screen.getByRole("button", { name: /GitHub/ })).toBeTruthy();
    expect(screen.getByRole("button", { name: /Slack/ })).toBeTruthy();
    expect(screen.getAllByText("••••••")).toHaveLength(2);
    expect(mocks.getEntry).not.toHaveBeenCalled();
  });

  it("reveals only the requested group via per-group getEntry", async () => {
    mocks.getEntry.mockImplementation((id: string) =>
      Promise.resolve(full(id === "a" ? a : c, id === "a" ? "shared-one" : "shared-two")));
    render(ReusedPasswords, { groups: [["a", "b"], ["c", "d"]], entries: [a, b, c, d], onOpenEntry: vi.fn() });

    const revealButtons = screen.getAllByRole("button", { name: "显示重复密码" });
    await fireEvent.click(revealButtons[0]);
    expect(await screen.findByText("shared-one")).toBeTruthy();
    expect(screen.queryByText("shared-two")).toBeNull();
    await fireEvent.click(screen.getAllByRole("button", { name: "显示重复密码" })[0]);
    expect(await screen.findByText("shared-two")).toBeTruthy();
    // 每组按需取首个成员明文（V20），不整库拉取
    expect(mocks.getEntry).toHaveBeenCalledTimes(2);
    expect(mocks.getEntry).toHaveBeenNthCalledWith(1, "a", null);
    expect(mocks.getEntry).toHaveBeenNthCalledWith(2, "c", null);
  });

  it("masks and discards displayed plaintext when groups refresh", async () => {
    mocks.getEntry.mockResolvedValue(full(a, "shared-one"));
    const view = render(ReusedPasswords, { groups: [["a", "b"]], entries: [a, b], onOpenEntry: vi.fn() });
    await fireEvent.click(screen.getByRole("button", { name: "显示重复密码" }));
    expect(await screen.findByText("shared-one")).toBeTruthy();

    await view.rerender({ groups: [["c", "d"]], entries: [c, d], onOpenEntry: vi.fn() });
    expect(screen.queryByText("shared-one")).toBeNull();
    expect(screen.getByText("••••••")).toBeTruthy();
  });

  it("keeps the group masked and reports a failed plaintext request", async () => {
    mocks.getEntry.mockRejectedValue(new Error("locked"));
    render(ReusedPasswords, { groups: [["a", "b"]], entries: [a, b], onOpenEntry: vi.fn() });
    await fireEvent.click(screen.getByRole("button", { name: "显示重复密码" }));
    expect((await screen.findByRole("alert")).textContent).toContain("密码读取失败，请确认保险库未锁定");
    expect(screen.getByText("••••••")).toBeTruthy();
  });

  it("gives entries with the same title distinguishable accessible names", () => {
    const first = safe("first", "Portal");
    const second = safe("second", "Portal");
    render(ReusedPasswords, { groups: [["first", "second"]], entries: [first, second], onOpenEntry: vi.fn() });

    expect(screen.getByRole("button", { name: "Portal first@example.com https://first.example.com" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Portal second@example.com https://second.example.com" })).toBeTruthy();
  });

  it("opens the selected safe entry and renders the approved empty state", async () => {
    const onOpenEntry = vi.fn();
    const view = render(ReusedPasswords, { groups: [["a", "b"]], entries: [a, b], onOpenEntry });
    await fireEvent.click(screen.getByRole("button", { name: /GitHub/ }));
    expect(onOpenEntry).toHaveBeenCalledWith(a);
    await view.rerender({ groups: [], entries: [a, b], onOpenEntry });
    expect(screen.getByText("没有重复使用的密码")).toBeTruthy();
  });
});
