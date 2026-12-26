// @vitest-environment jsdom
/**
 * 聚焦候选下拉：聚焦用户名/密码框 → 防抖后列出该站候选，点击才填充（绝不自动填）。
 * 覆盖：锁定态解锁入口 / 只列不自动填 / 无候选静默收起 / 合成点击不填充 / Escape 与 pagehide 收起。
 */
import { describe, it, expect, vi, beforeEach } from "vitest";
import type { NmResponse } from "./types.js";

const PAGE_ORIGIN = "https://github.com";
const PW = "s3cret-pass";

function installChrome(scripted: { [cmd: string]: NmResponse | NmResponse[] }) {
  const sent: any[] = [];
  (globalThis as any).chrome = {
    runtime: {
      sendMessage: vi.fn(async (req: any) => {
        sent.push(req);
        const v = scripted[req.cmd];
        if (Array.isArray(v)) return v.shift() ?? { ok: false, error: "脚本耗尽" };
        return v ?? { ok: false, error: "未脚本化" };
      }),
      connect: vi.fn(() => ({
        onDisconnect: { addListener: vi.fn() },
        onMessage: { addListener: vi.fn() },
      })),
      onMessage: { addListener: vi.fn() },
      lastError: null,
    },
  };
  return { sent };
}

/** 注入登录表单并返回可聚焦的密码框 */
function injectLoginForm() {
  document.body.innerHTML = "";
  const form = document.createElement("form");
  const user = document.createElement("input");
  user.type = "text";
  user.name = "username";
  const pw = document.createElement("input");
  pw.type = "password";
  pw.name = "password";
  form.append(user, pw);
  document.body.appendChild(form);
  return { user, pw };
}

async function settled(ms = 200) {
  await new Promise((r) => setTimeout(r, ms));
}

async function loadContentScript() {
  return import("./content_script.ts");
}

beforeEach(() => {
  vi.resetModules();
  document.body.innerHTML = "";
  (globalThis as any).chrome = undefined;
});

describe("聚焦候选下拉", () => {
  it("聚焦密码框：防抖后搜索该站并弹候选下拉，只列候选、不自动填", async () => {
    const chrome0 = installChrome({
      search: { ok: true, data: [
        { id: "a", title: "GitHub", username: "me", url: "https://github.com/login", category: "工作" },
      ] },
    });
    const { pw } = injectLoginForm();
    const mod = await loadContentScript();
    await mod.openFocusDropdown(pw, PAGE_ORIGIN);
    await settled(20);

    expect(chrome0.sent.some((c) => c.cmd === "search")).toBe(true);
    const dd = document.getElementById("cipher-focus-dropdown");
    expect(dd).toBeTruthy();
    expect(dd!.textContent).toContain("GitHub");
    // 绝不自动填
    expect(pw.value).toBe("");
    expect(pw.dataset.autofilled).toBeUndefined();
  });

  it("多个候选（exact + 父域回退）合并平铺展示", async () => {
    // 多级域页面（mail.google.com）：首轮精确命中 + 注册域回退（google.com）各返回一条
    const chrome0 = installChrome({
      search: [
        { ok: true, data: [{ id: "a", title: "GH Mail", username: "me", url: "https://mail.google.com/login", category: "工作" }] },
        { ok: true, data: [{ id: "b", title: "GH Root", username: "x", url: "https://accounts.google.com/login", category: "工作" }] },
      ],
    });
    const { pw } = injectLoginForm();
    const mod = await loadContentScript();
    await mod.openFocusDropdown(pw, "https://mail.google.com/");
    await settled(20);

    const dd = document.getElementById("cipher-focus-dropdown");
    expect(dd).toBeTruthy();
    expect(dd!.textContent).toContain("GH Mail");
    expect(dd!.textContent).toContain("GH Root");
    expect(chrome0.sent.filter((c) => c.cmd === "search")).toHaveLength(2);
  });

  it("锁定态：下拉显示「解锁并继续」，点击（可信）发起 unlock", async () => {
    const chrome0 = installChrome({
      search: { ok: false, error: "保险库已锁定" },
      unlock: { ok: true, data: {} },
    });
    const { pw } = injectLoginForm();
    const mod = await loadContentScript();
    await mod.openFocusDropdown(pw, PAGE_ORIGIN);
    await settled(20);

    const dd = document.getElementById("cipher-focus-dropdown");
    expect(dd?.textContent).toContain("解锁并继续");

    const btn = dd!.querySelector("button")!;
    // jsdom 程序化 click → isTrusted=false → 不得发起 unlock
    btn.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true }));
    await settled(20);
    expect(chrome0.sent.some((c) => c.cmd === "unlock")).toBe(false);
  });

  it("无候选：静默收起，不弹空下拉", async () => {
    installChrome({ search: { ok: true, data: [] } });
    const { pw } = injectLoginForm();
    const mod = await loadContentScript();
    await mod.openFocusDropdown(pw, PAGE_ORIGIN);
    await settled(20);
    expect(document.getElementById("cipher-focus-dropdown")).toBeNull();
  });

  it("合成 mousedown 不触发填充（isTrusted=false）", async () => {
    const chrome0 = installChrome({
      search: { ok: true, data: [
        { id: "a", title: "GitHub", username: "me", url: "https://github.com/login", category: "工作" },
      ] },
    });
    const { pw } = injectLoginForm();
    const mod = await loadContentScript();
    await mod.openFocusDropdown(pw, PAGE_ORIGIN);
    await settled(20);

    const dd = document.getElementById("cipher-focus-dropdown")!;
    const row = dd.querySelector("div[style*='cursor']") as HTMLDivElement | null;
    expect(row).toBeTruthy();
    row!.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }));
    await settled(20);
    // 合成事件不发 get、不填充
    expect(chrome0.sent.some((c) => c.cmd === "get")).toBe(false);
    expect(pw.value).toBe("");
  });

  it("Escape 收起下拉", async () => {
    installChrome({
      search: { ok: true, data: [
        { id: "a", title: "GitHub", username: "me", url: "https://github.com/login", category: "工作" },
      ] },
    });
    const { pw } = injectLoginForm();
    const mod = await loadContentScript();
    await mod.openFocusDropdown(pw, PAGE_ORIGIN);
    await settled(20);
    expect(document.getElementById("cipher-focus-dropdown")).toBeTruthy();

    // keydown 监听挂在 document（capture），派发目标须为 document
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    expect(document.getElementById("cipher-focus-dropdown")).toBeNull();
  });

  it("pagehide 收起下拉与明文候选", async () => {
    installChrome({
      search: { ok: true, data: [
        { id: "a", title: "GitHub", username: "me", url: "https://github.com/login", category: "工作" },
      ] },
    });
    const { pw } = injectLoginForm();
    const mod = await loadContentScript();
    await mod.openFocusDropdown(pw, PAGE_ORIGIN);
    await settled(20);
    expect(document.getElementById("cipher-focus-dropdown")).toBeTruthy();

    window.dispatchEvent(new Event("pagehide"));
    expect(document.getElementById("cipher-focus-dropdown")).toBeNull();
    expect(document.body.innerHTML).not.toContain(PW);
  });

  it("非登录输入框（无密码框伴生）聚焦不触发下拉", async () => {
    installChrome({ search: { ok: true, data: [] } });
    document.body.innerHTML = "";
    const input = document.createElement("input");
    input.type = "text";
    input.name = "q"; // 搜索框
    document.body.appendChild(input);
    const mod = await loadContentScript();
    await mod.openFocusDropdown(input);
    await settled(20);
    expect(document.getElementById("cipher-focus-dropdown")).toBeNull();
  });
});
