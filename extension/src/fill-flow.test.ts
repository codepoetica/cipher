// @vitest-environment jsdom
/**
 * 智能直填 + 一键切换(spec 2026-09-02 §3)。
 * 覆盖:多候选直填最佳 + toast「已填充 XX ·[切换账号]」;面板只经切换到达;
 * 仅父域单候选也直填(08-25 曾强制面板,本 spec 放宽);pickCandidate 重新校验保留;无匹配 toast 不变。
 */
import { describe, it, expect, vi, beforeEach } from "vitest";
import type { SafeCandidate } from "./match-policy.js";
import type { NmResponse } from "./types.js";

const PAGE_URL = "https://github.com/login";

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

function injectLoginForm() {
  document.body.innerHTML = "";
  const form = document.createElement("form");
  const user = document.createElement("input");
  user.type = "text";
  user.name = "username";
  const pw = document.createElement("input");
  pw.type = "password";
  pw.name = "password";
  form.appendChild(user);
  form.appendChild(pw);
  document.body.appendChild(form);
  return { user, pw };
}

async function settled() {
  await new Promise((r) => setTimeout(r, 20));
}

async function loadContentScript() {
  return import("./content_script.ts");
}

/** 页 github.com/login:主域条目 exact,子域条目 registrable */
const E_TOP = { id: "top", title: "GitHub 主账号", username: "top@x.com", url: "https://github.com", category: "工作", favorite: true, last_used_at: 50 };
const E_SUB = { id: "sub", title: "GitHub 子域", username: "sub@x.com", url: "https://gist.github.com/x", category: "工作", favorite: false, last_used_at: 100 };

beforeEach(() => {
  vi.resetModules();
  document.body.innerHTML = "";
});

describe("content_script 智能直填 + 切换", () => {
  it("多候选:直填最佳候选(exact 优先),toast 提供「切换账号」,不自动弹面板", async () => {
    const chrome0 = installChrome({
      search: { ok: true, data: [E_SUB, E_TOP] },
      get: { ok: true, data: { username: "top@x.com", password: "p-top" } },
    });
    const { pw, user } = injectLoginForm();
    const mod = await loadContentScript();

    await mod.handleFill(pw, PAGE_URL);
    await settled();

    expect(chrome0.sent.some((m) => m.cmd === "get" && m.id === "top")).toBe(true);
    expect(pw.value).toBe("p-top");
    expect(user.value).toBe("top@x.com");
    const toast = document.getElementById("cipher-toast")!;
    expect(toast.textContent).toContain("已填充 GitHub 主账号");
    expect(toast.textContent).toContain("切换账号");
    expect(document.getElementById("cipher-chooser")).toBeNull(); // 面板不自动出现
  });

  it("仅父域命中的单候选也直填(08-25 曾强制面板,本 spec 放宽)", async () => {
    installChrome({
      search: { ok: true, data: [E_SUB] },
      get: { ok: true, data: { username: "sub@x.com", password: "p-gist" } },
    });
    const { pw } = injectLoginForm();
    const mod = await loadContentScript();

    // 页 api.github.com 对 gist.github.com 条目是 registrable
    await mod.handleFill(pw, "https://api.github.com/login");
    await settled();

    expect(pw.value).toBe("p-gist");
    expect(document.getElementById("cipher-chooser")).toBeNull();
  });

  it("点击「切换账号」展开候选面板(星标行带 ★)", async () => {
    installChrome({
      search: { ok: true, data: [E_SUB, E_TOP] },
      get: { ok: true, data: { username: "top@x.com", password: "p-top" } },
    });
    const { pw } = injectLoginForm();
    const mod = await loadContentScript();
    await mod.handleFill(pw, PAGE_URL);
    await settled();

    // jsdom 派发的 click 恒为 isTrusted=false(isTrusted 还是自身不可配置属性,无法覆写),
    // 而处理器有 isTrusted 防线(红线,不可弱化)——故直接以 isTrusted=true 的事件对象调用
    // onclick,模拟真实用户点击;合成派发被拒的负路径由下一用例在 DOM 层锁定
    const btn = document.querySelector("#cipher-toast button") as HTMLButtonElement;
    const trusted = { isTrusted: true, preventDefault: () => {} } as unknown as MouseEvent;
    (btn.onclick as (e: MouseEvent) => void)!.call(btn, trusted);
    const panel = document.getElementById("cipher-chooser")!;
    expect(panel.textContent).toContain("★ GitHub 主账号");
    expect(panel.textContent).toContain("GitHub 子域");
  });

  it("合成 click(isTrusted=false)不展开候选面板(切换按钮 isTrusted 防线)", async () => {
    installChrome({
      search: { ok: true, data: [E_SUB, E_TOP] },
      get: { ok: true, data: { username: "top@x.com", password: "p-top" } },
    });
    const { pw } = injectLoginForm();
    const mod = await loadContentScript();
    await mod.handleFill(pw, PAGE_URL);
    await settled();

    (document.querySelector("#cipher-toast button") as HTMLButtonElement).click(); // jsdom 恒 isTrusted=false
    expect(document.getElementById("cipher-chooser")).toBeNull(); // 页面脚本无法借合成点击调起面板
  });

  it("切换面板点选:pickCandidate 重新校验通过后覆盖填充(显式 pageUrl 注入)", async () => {
    const chrome0 = installChrome({
      search: { ok: true, data: [E_SUB] },
      get: [
        { ok: true, data: { username: "sub@x.com", password: "p1" } },
        { ok: true, data: { username: "sub@x.com", password: "p2" } },
      ],
    });
    const { pw, user } = injectLoginForm();
    const mod = await loadContentScript();
    await mod.handleFill(pw, "https://api.github.com/login");
    await settled();
    expect(pw.value).toBe("p1");

    const cand: SafeCandidate = { id: "sub", title: "GitHub 子域", username: "sub@x.com", url: "https://gist.github.com/x", category: "工作", favorite: false, lastUsedAt: 100, match: "registrable" };
    await mod.pickCandidate(cand, pw, "https://api.github.com/other");
    await settled();

    expect(chrome0.sent.some((m) => m.cmd === "get" && m.id === "sub")).toBe(true);
    expect(pw.value).toBe("p2");
    expect(user.value).toBe("sub@x.com");
  });

  it("pickCandidate 重新校验:页面已导航到不匹配域 → 拒绝填充(防线保留)", async () => {
    const chrome0 = installChrome({ search: { ok: true, data: [E_SUB] } });
    const { pw, user } = injectLoginForm();
    const mod = await loadContentScript();

    const cand: SafeCandidate = { id: "sub", title: "GitHub 子域", username: "sub@x.com", url: "https://gist.github.com/x", category: "工作", favorite: false, lastUsedAt: 100, match: "registrable" };
    await mod.pickCandidate(cand, pw, "https://evil.com/page");
    await settled();

    expect(chrome0.sent.some((m) => m.cmd === "get")).toBe(false); // 绝不取明文
    expect(pw.value).toBe("");
    expect(user.value).toBe("");
    expect(document.getElementById("cipher-toast")!.textContent).toContain("不匹配");
  });

  it("registrable 最佳补全:首轮子串命中同域子域条目时,合并注册域搜索让顶级域名条目胜出", async () => {
    // t.example.com 页:admin.fat.t.example.com 因「fat.t.example.com ⊃ t.example.com」子串命中首轮,
    // example.com 条目只在注册域二次搜索中出现;合并去重后 isDomainRoot 排序应选 example.com
    const E_FAT = { id: "fat", title: "Example 管理", username: "admin@example.com", url: "https://admin.fat.t.example.com", category: "工作", favorite: false, last_used_at: 999 };
    const E_ROOT = { id: "root", title: "Example", username: "u@example.com", url: "https://example.com", category: "工作", favorite: false, last_used_at: 1 };
    const chrome0 = installChrome({
      search: [
        { ok: true, data: [E_FAT] },
        { ok: true, data: [E_FAT, E_ROOT] },
      ],
      get: { ok: true, data: { username: "u@example.com", password: "p-root" } },
    });
    const { pw, user } = injectLoginForm();
    const mod = await loadContentScript();

    await mod.handleFill(pw, "https://t.example.com/login");
    await settled();

    expect(chrome0.sent.filter((m) => m.cmd === "search").map((m) => m.query)).toEqual(["t.example.com", "example.com"]);
    expect(chrome0.sent.some((m) => m.cmd === "get" && m.id === "root")).toBe(true);
    expect(pw.value).toBe("p-root");
    expect(user.value).toBe("u@example.com");
  });

  it("两轮搜索均无匹配 → toast 未找到匹配的条目", async () => {
    installChrome({ search: [{ ok: true, data: [] }, { ok: true, data: [] }] });
    const { pw } = injectLoginForm();
    const mod = await loadContentScript();

    await mod.handleFill(pw, PAGE_URL);
    await settled();

    expect(document.getElementById("cipher-toast")!.textContent).toContain("未找到匹配的条目");
  });

  it("切换 toast 时长常量 8s(spec §3:2.5s 错误 toast 不受影响)", async () => {
    const mod = await loadContentScript();
    expect(mod.TOAST_SWITCH_MS).toBe(8000);
  });
});
