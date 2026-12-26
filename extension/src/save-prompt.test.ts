// @vitest-environment jsdom
/**
 * Task 4：提交捕获与保存确认（fail-closed）。
 * 覆盖：合成 submit / 空密码 / 非登录表单一律不询问；
 * 可信提交后仅展示提示条（绝不自动入库）；明文候选只存在于内存、不进 DOM；
 * 保存按钮只响应可信点击；取消 / pagehide 即清空临时候选。
 */
import { describe, it, expect, vi, beforeEach } from "vitest";
import type { NmResponse } from "./types.js";

/** vitest jsdom 默认页面地址 */
const PAGE_ORIGIN = "http://localhost:3000";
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

/** 注入登录表单；withPassword=false 模拟非登录表单 */
function injectLoginForm(opts?: { withPassword?: boolean; password?: string }) {
  document.body.innerHTML = "";
  const form = document.createElement("form");
  let user: HTMLInputElement | null = null;
  let pw: HTMLInputElement | null = null;
  if (opts?.withPassword !== false) {
    user = document.createElement("input");
    user.type = "text";
    user.name = "username";
    user.value = "alice@ex.com";
    pw = document.createElement("input");
    pw.type = "password";
    pw.name = "password";
    pw.value = opts?.password ?? PW;
    form.appendChild(user);
    form.appendChild(pw);
  }
  const btn = document.createElement("button");
  btn.textContent = "登录";
  form.appendChild(btn);
  document.body.appendChild(form);
  return { user, pw, form };
}

async function settled() {
  await new Promise((r) => setTimeout(r, 20));
}

async function loadContentScript() {
  return import("./content_script.ts");
}

beforeEach(() => {
  vi.resetModules();
  document.body.innerHTML = "";
});

describe("content_script 提交捕获与保存确认", () => {
  it("合成 submit（isTrusted=false）不触发任何请求与提示", async () => {
    const chrome0 = installChrome({ search: { ok: true, data: [] } });
    injectLoginForm();
    await loadContentScript();
    await settled();

    document.querySelector("form")!.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    await settled();

    expect(chrome0.sent.length).toBe(0);
    expect(document.getElementById("cipher-save-prompt")).toBeNull();
  });

  it("无密码框的表单提交：不询问、不发任何消息", async () => {
    const chrome0 = installChrome({ search: { ok: true, data: [] } });
    const { form } = injectLoginForm({ withPassword: false });
    const mod = await loadContentScript();

    await mod.offerSave(form);
    await settled();

    expect(chrome0.sent.some((c) => c.cmd === "search")).toBe(false);
    expect(document.getElementById("cipher-save-prompt")).toBeNull();
  });

  it("空密码提交：fail-closed 不询问，且清掉旧提示", async () => {
    const chrome0 = installChrome({ search: { ok: true, data: [] } });
    const a = injectLoginForm();
    const mod = await loadContentScript();
    await mod.offerSave(a.form);
    await settled();
    expect(document.getElementById("cipher-save-prompt")).toBeTruthy();

    // 第二次提交密码为空：旧提示被清掉，也不再发起新询问
    chrome0.sent.length = 0;
    a.pw!.value = "";
    await mod.offerSave(a.form);
    await settled();
    expect(chrome0.sent.length).toBe(0);
    expect(document.getElementById("cipher-save-prompt")).toBeNull();
  });

  it("可信提交新站点：先 search 再出提示条「保存到密语」，绝不自动发 save", async () => {
    const chrome0 = installChrome({ search: { ok: true, data: [] } });
    const { form } = injectLoginForm();
    const mod = await loadContentScript();

    await mod.offerSave(form);
    await settled();

    expect(chrome0.sent.some((c) => c.cmd === "search")).toBe(true);
    expect(chrome0.sent.some((c) => c.cmd === "save")).toBe(false);
    const bar = document.getElementById("cipher-save-prompt");
    expect(bar).toBeTruthy();
    expect(bar!.textContent).toContain("保存到密语");
  });

  it("同站已有条目：文案走「更新密码」而非新建", async () => {
    const chrome0 = installChrome({
      search: { ok: true, data: [{ id: "a", title: "Local", username: "alice@ex.com", url: `${PAGE_ORIGIN}/login`, category: "工作" }] },
    });
    const { form } = injectLoginForm();
    const mod = await loadContentScript();

    await mod.offerSave(form);
    await settled();

    const bar = document.getElementById("cipher-save-prompt");
    expect(bar?.textContent).toContain("更新密码");
    expect(chrome0.sent.some((c) => c.cmd === "save")).toBe(false);
  });

  it("连接异常（锁定/未连接）时不出提示条、不发 save", async () => {
    const chrome0 = installChrome({ search: { ok: false, error: "保险库已锁定" } });
    const { form } = injectLoginForm();
    const mod = await loadContentScript();

    await mod.offerSave(form);
    await settled();

    expect(document.getElementById("cipher-save-prompt")).toBeNull();
    expect(chrome0.sent.some((c) => c.cmd === "save")).toBe(false);
  });

  it("提示条 DOM 绝不包含明文密码", async () => {
    installChrome({ search: { ok: true, data: [] } });
    const { form } = injectLoginForm();
    const mod = await loadContentScript();

    await mod.offerSave(form);
    await settled();

    expect(document.body.innerHTML).not.toContain(PW);
    expect(document.getElementById("cipher-save-prompt")!.outerHTML).not.toContain(PW);
  });

  it("确认保存：发送且仅发送一条完整 save 消息，随后清空提示", async () => {
    const chrome0 = installChrome({
      search: { ok: true, data: [] },
      save: { ok: true },
    });
    const { form } = injectLoginForm();
    const mod = await loadContentScript();
    await mod.offerSave(form);
    await settled();

    await mod.confirmSave();
    await settled();

    expect(chrome0.sent.filter((c) => c.cmd === "save")).toEqual([
      { cmd: "save", host: PAGE_ORIGIN, username: "alice@ex.com", password: PW },
    ]);
    expect(document.getElementById("cipher-save-prompt")).toBeNull();
  });

  it("保存按钮上的合成 click（isTrusted=false）不发 save", async () => {
    const chrome0 = installChrome({ search: { ok: true, data: [] }, save: { ok: true } });
    const { form } = injectLoginForm();
    const mod = await loadContentScript();
    await mod.offerSave(form);
    await settled();

    const btn = document.querySelector<HTMLButtonElement>("#cipher-save-prompt button.save")!;
    // jsdom 里程序化派发的 click 必然 isTrusted=false，正合语义
    btn.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true }));
    await settled();

    expect(chrome0.sent.some((c) => c.cmd === "save")).toBe(false);
    // 候选仍在：用户随后的真实点击仍可保存
    expect(document.getElementById("cipher-save-prompt")).toBeTruthy();
    await mod.confirmSave();
    await settled();
    expect(chrome0.sent.some((c) => c.cmd === "save")).toBe(true);
  });

  it("取消：清空提示与临时候选，后续 confirmSave 无效果", async () => {
    const chrome0 = installChrome({ search: { ok: true, data: [] }, save: { ok: true } });
    const { form } = injectLoginForm();
    const mod = await loadContentScript();
    await mod.offerSave(form);
    await settled();

    mod.dismissSavePrompt();
    expect(document.getElementById("cipher-save-prompt")).toBeNull();

    await mod.confirmSave();
    await settled();
    expect(chrome0.sent.some((c) => c.cmd === "save")).toBe(false);
  });

  it("pagehide 清空提示与临时候选（防导航后残留明文）", async () => {
    const chrome0 = installChrome({ search: { ok: true, data: [] }, save: { ok: true } });
    const { form } = injectLoginForm();
    const mod = await loadContentScript();
    await mod.offerSave(form);
    await settled();
    expect(document.getElementById("cipher-save-prompt")).toBeTruthy();

    window.dispatchEvent(new Event("pagehide"));
    await mod.confirmSave();
    await settled();

    expect(document.getElementById("cipher-save-prompt")).toBeNull();
    expect(chrome0.sent.some((c) => c.cmd === "save")).toBe(false);
  });

  it("改密表单（双密码框）：捕获的是新密码框，绝不把当前密码当新密码保存", async () => {
    const chrome0 = installChrome({ search: { ok: true, data: [] }, save: { ok: true } });
    document.body.innerHTML = "";
    const form = document.createElement("form");
    const user = document.createElement("input");
    user.type = "text";
    user.name = "username";
    user.value = "alice@ex.com";
    const current = document.createElement("input");
    current.type = "password";
    current.name = "current_password";
    current.value = "OLD-current-pw";
    const fresh = document.createElement("input");
    fresh.type = "password";
    fresh.name = "new_password";
    fresh.value = "NEW-pass-99";
    form.append(user, current, fresh);
    document.body.appendChild(form);

    const mod = await loadContentScript();
    await mod.offerSave(form);
    await settled();
    await mod.confirmSave();
    await settled();

    const saves = chrome0.sent.filter((c) => c.cmd === "save");
    expect(saves).toHaveLength(1);
    expect(saves[0].password).toBe("NEW-pass-99");
    expect(saves[0].password).not.toBe("OLD-current-pw");
    // 明文只进消息，不进 DOM
    expect(document.body.innerHTML).not.toContain("NEW-pass-99");
  });

  it("autocomplete=new-password 优先于位置：即使它在旧密码框之前也取它", async () => {
    const chrome0 = installChrome({ search: { ok: true, data: [] }, save: { ok: true } });
    document.body.innerHTML = "";
    const form = document.createElement("form");
    const fresh = document.createElement("input");
    fresh.type = "password";
    fresh.name = "password_new";
    fresh.setAttribute("autocomplete", "new-password");
    fresh.value = "ATTR-new-pw";
    const current = document.createElement("input");
    current.type = "password";
    current.name = "old";
    current.value = "OLD-later-pw";
    form.append(fresh, current);
    document.body.appendChild(form);

    const mod = await loadContentScript();
    await mod.offerSave(form);
    await settled();
    await mod.confirmSave();
    await settled();

    const saves = chrome0.sent.filter((c) => c.cmd === "save");
    expect(saves).toHaveLength(1);
    expect(saves[0].password).toBe("ATTR-new-pw");
  });
});
