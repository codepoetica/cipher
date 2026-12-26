// @vitest-environment jsdom
import "@testing-library/svelte/vitest";
import { within } from "@testing-library/dom";
import { fireEvent, render, screen } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Entry } from "$lib/types";
import ChangePasswordAssistant from "./ChangePasswordAssistant.svelte";
import { BIOMETRIC_ERROR_PREFIX } from "../common/sensitive-action";

vi.hoisted(() => {
  window.matchMedia = () => ({
    matches: false,
    media: "",
    onchange: null,
    addListener() {},
    removeListener() {},
    addEventListener() {},
    removeEventListener() {},
    dispatchEvent() { return false; },
  });
  Element.prototype.animate = (() => ({
    finished: Promise.resolve(), cancel() {}, commitStyles() {},
  })) as unknown as typeof Element.prototype.animate;
});

const mocks = vi.hoisted(() => ({
  generatePassword: vi.fn(),
  duplicateSiblings: vi.fn(),
  entryHistory: vi.fn(),
}));
vi.mock("$lib/api", () => ({ api: mocks }));

const NEW_PW = "Generated-Pw-9a";

const entry: Entry = {
  id: "e1",
  title: "GitHub",
  username: "me@example.com",
  password: "current-secret",
  url: "https://github.com",
  notes: "",
  categories: [],
  created_at: 0,
  updated_at: 0,
  totp_secret: null,
  password_changed_at: Math.floor(Date.now() / 1000) - 86400 * 100, // 已用约 100 天
  password_history: [],
  last_used_at: 0,
  favorite: false,
  deleted_at: null,
  custom_fields: [],
};

function renderAssistant() {
  return render(ChangePasswordAssistant, {
    entry,
    clipboardClearSeconds: 30,
    onclose: vi.fn(),
    ondone: vi.fn(),
  });
}

beforeEach(() => {
  for (const fn of Object.values(mocks)) fn.mockReset();
  mocks.generatePassword.mockResolvedValue(NEW_PW);
  mocks.duplicateSiblings.mockResolvedValue([]);
});

describe("ChangePasswordAssistant 历史复查的回退接线（审查 F-I1）", () => {
  it("历史命中复用时结果原样透传并给出警告；首次调用不带令牌且不弹任何确认框", async () => {
    mocks.entryHistory.mockResolvedValue([
      { password: NEW_PW, changed_at: Math.floor(Date.now() / 1000) - 3600 },
    ]);
    renderAssistant();

    await fireEvent.click(screen.getByRole("button", { name: "生成新密码" }));

    expect(await screen.findByDisplayValue(NEW_PW)).toBeTruthy(); // 新密码已生成
    expect(await screen.findByText(/该密码曾在/)).toBeTruthy();   // 复用警告来自执行器透传的结果
    expect(mocks.generatePassword).toHaveBeenCalledTimes(1);
    expect(mocks.entryHistory).toHaveBeenCalledTimes(1);
    expect(mocks.entryHistory).toHaveBeenCalledWith("e1", null); // 首呼无令牌
    expect(screen.queryByText(/生物识别不可用/)).toBeNull();     // 首呼成功不触发回退确认
  });

  it("生物门拒绝时弹主密码确认框，取消后生成本身照常完成（非阻塞）", async () => {
    mocks.entryHistory.mockRejectedValue(`${BIOMETRIC_ERROR_PREFIX}身份验证未通过`);
    renderAssistant();

    await fireEvent.click(screen.getByRole("button", { name: "生成新密码" }));

    // 默认装配弹出真实回退确认框；在框内点「取消」
    const notice = await screen.findByText(/生物识别不可用或已取消/);
    const fallbackModal = notice.closest(".sa-modal") as HTMLElement;
    expect(fallbackModal).toBeTruthy();
    await fireEvent.click(within(fallbackModal).getByRole("button", { name: "取消" }));

    // 取消后：生成结果保留、无重复警告、「再生成」可用——历史复查绝不阻塞生成本身
    expect(await screen.findByDisplayValue(NEW_PW)).toBeTruthy();
    expect(screen.queryByText(/该密码曾在/)).toBeNull();
    expect(screen.getByRole("button", { name: "再生成" })).toBeTruthy();
    expect(mocks.generatePassword).toHaveBeenCalledTimes(1);
    expect(mocks.entryHistory).toHaveBeenCalledTimes(1);
    expect(screen.queryByText(/生物识别不可用/)).toBeNull(); // 确认框已随结算卸载
  });
});
