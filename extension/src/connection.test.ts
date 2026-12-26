// @vitest-environment jsdom
/**
 * 页面内钥匙与弹窗共用连接状态与分级填充结果的对齐测试。
 * 覆盖：locked → 直接弹解锁(失败回退「解锁并继续」状态条)、未连接 → 「请启动 Cipher 桌面应用」、
 * 连接恢复 → 不刷新页面自动重试搜索；fill(智能直填+切换) / reject 与 popup 同一决策结果。
 * spec 2026-09-04:锁定态一键解锁,chip 从默认路径降级为失败重试回退。
 */
import { describe, it, expect, vi, beforeEach } from "vitest";
import { classifyStatus, CONN_COPY, type NmResponse } from "./types.js";
import { chooseFill, canFill, classifyMatch, type SafeCandidate } from "./match-policy.js";

/** 页面与条目夹具 */
const PAGE = "https://github.com/login";
const EXACT_A: SafeCandidate = { id: "a", title: "GitHub-alice", username: "alice", url: "https://github.com/login", category: "工作", favorite: false, lastUsedAt: 0, match: "exact" };
const EXACT_B: SafeCandidate = { id: "b", title: "GitHub-bob", username: "bob", url: "https://github.com/session", category: "工作", favorite: false, lastUsedAt: 0, match: "exact" };
const REG_M1: SafeCandidate = { id: "m1", title: "Google", username: "guser", url: "https://mail.google.com/inbox", category: "工作", favorite: false, lastUsedAt: 0, match: "registrable" };

describe("classifyStatus 共享状态映射", () => {
  it("ok 响应 → unlocked", () => {
    expect(classifyStatus({ ok: true, data: { unlocked: true, count: 1 } } as NmResponse)).toBe("unlocked");
  });
  it("保险库已锁定 → locked", () => {
    expect(classifyStatus({ ok: false, error: "保险库已锁定" })).toBe("locked");
  });
  it("Native Messaging 断开 → disconnected", () => {
    expect(classifyStatus({ ok: false, error: "Error: Native Messaging 断开" })).toBe("disconnected");
  });
  it("无响应（sendMessage 失败）→ disconnected", () => {
    expect(classifyStatus(null)).toBe("disconnected");
    expect(classifyStatus(undefined)).toBe("disconnected");
  });
  it("其余连接类错误 → disconnected（fail-closed）", () => {
    expect(classifyStatus({ ok: false, error: "指定原生消息主机未注册" })).toBe("disconnected");
  });

  it("状态文案：locked 提供「解锁并继续」动作", () => {
    expect(CONN_COPY.locked.action).toBe("解锁并继续");
  });
  it("状态文案：disconnected 提示「请启动 Cipher 桌面应用」", () => {
    expect(CONN_COPY.disconnected.hint).toBe("请启动 Cipher 桌面应用");
  });
  it("unlocked 无动作无提示", () => {
    expect(CONN_COPY.unlocked.action).toBeNull();
    expect(CONN_COPY.unlocked.hint).toBeNull();
  });
});

describe("match 分级与 popup 一致", () => {
  const entries = [
    { id: "a", title: "GitHub-alice", username: "alice", url: "https://github.com/login", category: "工作" },
    { id: "p", title: "PayPal", username: "alice", url: "https://paypal.com/login", category: "生活" },
  ];
  it("唯一 exact → fill，popup 与页面内最终都可填充（best 即该条目）", () => {
    const d = chooseFill([entries[0]], PAGE);
    expect(d.kind).toBe("fill");
    expect(canFill(d)).toBe(true);
    if (d.kind === "fill") {
      expect(d.best.id).toBe("a");
      expect(d.candidates).toHaveLength(1);
    }
  });
  it("多 exact → fill（直填 best 不再强制显式选择），candidates 按优先级排序且 best 在首位", () => {
    const d = chooseFill([entries[0], { ...entries[0], id: "b", url: "https://github.com/session" }], PAGE);
    expect(d.kind).toBe("fill");
    expect(canFill(d)).toBe(true);
    if (d.kind === "fill") {
      // 两条同级同权（均 exact / 非星标 / 顶级域名 / 从未使用）→ 稳定数组序
      expect(d.candidates.map((c) => c.id)).toEqual(["a", "b"]);
      expect(d.best.id).toBe(d.candidates[0].id);
    }
  });
  it("reject（含跨站条目）→ 永不可填充", () => {
    const d = chooseFill([entries[1]], PAGE);
    expect(d.kind).toBe("reject");
    expect(canFill(d)).toBe(false);
  });
});

// ---------- 页面内内容脚本流程（jsdom + chrome 桩） ----------

/** 安装内容脚本所需的 chrome 桩；返回可编程的消息序列与记录器 */
function installContentChrome(scripted: NmResponse[] | { [cmd: string]: NmResponse | NmResponse[] }) {
  const sent: any[] = [];
  const runtimeListeners: any[] = [];
  let seq: NmResponse[] = [];
  if (Array.isArray(scripted)) seq = [...scripted];
  const byCmd = !Array.isArray(scripted) ? scripted : null;
  let callIdx = 0;

  const respond = (req: any): NmResponse => {
    if (byCmd) {
      const v = byCmd[req.cmd];
      if (Array.isArray(v)) return v.shift() ?? { ok: false, error: "脚本耗尽" };
      return v ?? { ok: false, error: "未脚本化" };
    }
    void req;
    const r = seq.shift();
    if (r) return r;
    return { ok: true, data: [] };
  };

  (globalThis as any).chrome = {
    runtime: {
      sendMessage: vi.fn(async (req: any) => {
        sent.push(req);
        return respond(req);
      }),
      connect: vi.fn(() => ({
        onDisconnect: { addListener: vi.fn() },
        onMessage: { addListener: vi.fn() },
      })),
      onMessage: {
        addListener: vi.fn((fn: any) => {
          runtimeListeners.push(fn);
        }),
      },
      lastError: null,
    },
  };
  return {
    sent,
    runtimeListeners,
    /** 以 content_script 注册的 onMessage 监听器身份模拟 SW 广播 */
    broadcastReconnect: () => {
      for (const fn of runtimeListeners) {
        fn({ cmd: "nm-reconnected" }, {}, () => {});
      }
    },
    resetCalls: () => {
      sent.length = 0;
      callIdx = 0;
    },
  };
  void callIdx;
}

/** 注入密码框 + 用户名框（模拟登录页） */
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
  return { user, pw, form };
}

async function settled() {
  await new Promise((r) => setTimeout(r, 20));
}

async function loadContentScript() {
  const mod = await import("./content_script.ts");
  return mod;
}

beforeEach(() => {
  vi.resetModules();
  document.body.innerHTML = "";
});

describe("content_script 连接状态与填充流程", () => {
  it("锁定态：🔑 直接弹解锁(无需点 chip),成功后自动搜索填充,chip 不出现", async () => {
    const chrome0 = installContentChrome({
      search: [
        { ok: false, error: "保险库已锁定" },
        { ok: true, data: [{ id: "a", title: "GitHub", username: "alice@ex.com", url: "https://github.com/login", category: "工作" }] },
      ],
      unlock: { ok: true },
      get: { ok: true, data: { username: "alice@ex.com", password: "s3cret-pass", notes: "备注不入页面" } },
    });
    const { pw, user } = injectLoginForm();
    const mod = await loadContentScript();
    await mod.handleFill(pw, PAGE);
    await settled();

    // 无需任何中间点击:unlock 已发出、chip 从未出现、填充已完成
    expect(chrome0.sent.some((c) => c.cmd === "unlock")).toBe(true);
    expect(document.getElementById("cipher-status-chip")).toBeNull();
    expect(chrome0.sent.some((c) => c.cmd === "get" && c.id === "a")).toBe(true);
    expect(user.value).toBe("alice@ex.com");
    expect(pw.value).toBe("s3cret-pass");
  });

  it("锁定态解锁失败/取消:状态条重现提供重试入口 + toast 透出错误,绝不 get", async () => {
    const chrome0 = installContentChrome({
      search: { ok: false, error: "保险库已锁定" },
      unlock: { ok: false, error: "用户取消了验证" },
    });
    const { pw } = injectLoginForm();
    const mod = await loadContentScript();
    await mod.handleFill(pw, PAGE);
    await settled();

    const chip = document.getElementById("cipher-status-chip");
    expect(chip).toBeTruthy();
    expect(chip!.textContent).toContain("已锁定");
    expect(chip!.textContent).toContain(CONN_COPY.locked.action);
    expect(document.getElementById("cipher-toast")!.textContent).toContain("用户取消了验证");
    expect(chrome0.sent.some((c) => c.cmd === "get")).toBe(false);
  });

  it("解锁失败后重试(unlockAndContinue):解锁 → 重试搜索 → 填充,chip 消失", async () => {
    const chrome0 = installContentChrome({
      search: [
        { ok: false, error: "保险库已锁定" },
        { ok: true, data: [{ id: "a", title: "GitHub", username: "alice@ex.com", url: "https://github.com/login", category: "工作" }] },
      ],
      unlock: [{ ok: false, error: "用户取消了验证" }, { ok: true }],
      get: { ok: true, data: { username: "alice@ex.com", password: "s3cret-pass" } },
    });
    const { pw, user } = injectLoginForm();
    const mod = await loadContentScript();
    await mod.handleFill(pw, PAGE);
    await settled();
    expect(document.getElementById("cipher-status-chip")).toBeTruthy();

    // jsdom 无法产生 isTrusted 点击(按钮防线由 fill-flow 既有用例覆盖),
    // 重试入口沿用既有模式直调导出的 unlockAndContinue 验证
    await mod.unlockAndContinue(pw, PAGE);
    await settled();

    expect(chrome0.sent.filter((c) => c.cmd === "unlock")).toHaveLength(2);
    expect(chrome0.sent.some((c) => c.cmd === "get" && c.id === "a")).toBe(true);
    expect(user.value).toBe("alice@ex.com");
    expect(pw.value).toBe("s3cret-pass");
    expect(document.getElementById("cipher-status-chip")).toBeNull();
  });

  it("重连广播触发的陈旧重试：锁定态只重现 chip，绝不自动 unlock", async () => {
    const chrome0 = installContentChrome({
      search: [
        { ok: false, error: "保险库已锁定" }, // 🔑 手势：锁定
        { ok: false, error: "保险库已锁定" }, // 重连陈旧重试：仍锁定
        { ok: true, data: [{ id: "a", title: "GitHub", username: "alice@ex.com", url: "https://github.com/login", category: "工作" }] },
      ],
      unlock: [{ ok: false, error: "用户取消了验证" }, { ok: true }],
      get: { ok: true, data: { username: "alice@ex.com", password: "s3cret-pass" } },
    });
    const { pw, user } = injectLoginForm();
    const mod = await loadContentScript();
    await mod.handleFill(pw, PAGE);
    await settled();

    // 手势解锁被取消：chip 重试入口出现，unlock 恰 1 次
    expect(document.getElementById("cipher-status-chip")).toBeTruthy();
    expect(chrome0.sent.filter((c) => c.cmd === "unlock")).toHaveLength(1);

    // 桌面端重连广播 → 陈旧重试（分钟/小时前）：search 仍锁定也绝不自动弹解锁，
    // unlock 总数仍为 1，只重现 chip 等用户显式点击
    chrome0.broadcastReconnect();
    await settled();
    expect(chrome0.sent.filter((c) => c.cmd === "search").length).toBeGreaterThanOrEqual(2);
    expect(chrome0.sent.filter((c) => c.cmd === "unlock")).toHaveLength(1);
    expect(document.getElementById("cipher-status-chip")).toBeTruthy();

    // 用户显式点击 chip 按钮（可信手势）→ 解锁成功 → 自动搜索填充
    const btn = document.querySelector("#cipher-status-chip button") as HTMLButtonElement;
    const trusted = { isTrusted: true, preventDefault: () => {} } as unknown as MouseEvent;
    (btn.onclick as (e: MouseEvent) => void)!.call(btn, trusted);
    await settled();

    expect(chrome0.sent.filter((c) => c.cmd === "unlock")).toHaveLength(2);
    expect(chrome0.sent.some((c) => c.cmd === "get" && c.id === "a")).toBe(true);
    expect(user.value).toBe("alice@ex.com");
    expect(pw.value).toBe("s3cret-pass");
    expect(document.getElementById("cipher-status-chip")).toBeNull();
  });

  it("未连接：显示「请启动 Cipher 桌面应用」，绝不 get；恢复连接后不刷新页面自动重试", async () => {
    const chrome0 = installContentChrome([
      { ok: false, error: "Error: Native Messaging 断开" },
      { ok: true, data: [{ id: "a", title: "GitHub", username: "alice@ex.com", url: "https://github.com/login", category: "工作" }] },
      { ok: true, data: { username: "alice@ex.com", password: "s3cret-pass" } },
    ]);
    const { pw, user } = injectLoginForm();
    const mod = await loadContentScript();
    await mod.handleFill(pw, PAGE);
    await settled();

    const chip = document.getElementById("cipher-status-chip");
    expect(chip).toBeTruthy();
    expect(chip!.textContent).toContain(CONN_COPY.disconnected.hint);
    expect(chrome0.sent.some((c) => c.cmd === "get")).toBe(false);

    // 模拟 SW 广播 nm-reconnected：不重载页面（jsdom 无法导航），直接重试搜索并完成填充
    chrome0.broadcastReconnect();
    await settled();

    expect(chrome0.sent.filter((c) => c.cmd === "search").length).toBeGreaterThanOrEqual(2);
    expect(pw.value).toBe("s3cret-pass");
    expect(user.value).toBe("alice@ex.com");
  });

  it("direct：唯一 exact 候选直接 get 并填充", async () => {
    const chrome0 = installContentChrome({
      search: { ok: true, data: [{ id: "a", title: "GitHub", username: "alice@ex.com", url: "https://github.com/login", category: "工作" }] },
      get: { ok: true, data: { username: "alice@ex.com", password: "s3cret-pass" } },
    });
    const { pw } = injectLoginForm();
    const mod = await loadContentScript();
    await mod.handleFill(pw, PAGE);
    await settled();

    expect(pw.value).toBe("s3cret-pass");
    expect(chrome0.sent.some((c) => c.cmd === "get" && c.id === "a")).toBe(true);
  });

  it("多 exact：直填 best（立即 get + 填充），面板不自动出现，仅经「切换账号」展开后再选", async () => {
    const chrome0 = installContentChrome({
      search: { ok: true, data: [
        { id: "a", title: "GitHub-alice", username: "alice", url: "https://github.com/login", category: "工作" },
        { id: "b", title: "GitHub-bob", username: "bob", url: "https://github.com/session", category: "工作" },
      ] },
      get: [
        { ok: true, data: { username: "alice", password: "a-pass" } },
        { ok: true, data: { username: "bob", password: "b-pass" } },
      ],
    });
    const { pw, user } = injectLoginForm();
    const mod = await loadContentScript();
    await mod.handleFill(pw, PAGE);
    await settled();

    // best(alice)立即填充：get 已发生，不再有「未选择前绝不 get」的中间面板
    expect(chrome0.sent.some((c) => c.cmd === "get" && c.id === "a")).toBe(true);
    expect(pw.value).toBe("a-pass");
    expect(user.value).toBe("alice");
    expect(document.getElementById("cipher-chooser")).toBeNull(); // 面板不自动出现
    const toast = document.getElementById("cipher-toast")!;
    expect(toast.textContent).toContain("已填充 GitHub-alice");
    const toastBtns = toast.querySelectorAll("button");
    expect(toastBtns.length).toBe(1); // 唯一动作：切换账号
    expect(toastBtns[0].type).toBe("button"); // 按钮在表单 DOM 内也绝不连带提交

    // 可信点击「切换账号」展开面板：全量候选，未点选前绝不取非 best 明文
    const trusted = { isTrusted: true, preventDefault: () => {} } as unknown as MouseEvent;
    (toastBtns[0].onclick as (e: MouseEvent) => void)!.call(toastBtns[0], trusted);
    const panel = document.getElementById("cipher-chooser");
    expect(panel).toBeTruthy();
    expect(panel!.textContent).toContain("GitHub-alice");
    expect(panel!.textContent).toContain("GitHub-bob");
    const picks = panel!.querySelectorAll("button.pick");
    expect(picks.length).toBe(2);
    // 面板按钮必须是 type=button（防表单连带提交）
    for (const b of Array.from(picks)) expect((b as HTMLButtonElement).type).toBe("button");
    expect(chrome0.sent.some((c) => c.cmd === "get" && c.id === "b")).toBe(false);

    // 显式选择 bob → get + 覆盖填充
    await mod.pickCandidate(EXACT_B, pw, PAGE);
    await settled();
    expect(chrome0.sent.some((c) => c.cmd === "get" && c.id === "b")).toBe(true);
    expect(pw.value).toBe("b-pass");
  });

  it("父域候选：直填 best 且 toast 可切换，切换面板保留「父域匹配」标识，选择后填充", async () => {
    const chrome0 = installContentChrome({
      search: { ok: true, data: [{ id: "m1", title: "Google", username: "guser", url: "https://mail.google.com/inbox", category: "工作" }] },
      get: { ok: true, data: { username: "guser", password: "g-pass" } },
    });
    const { pw } = injectLoginForm();
    const DRIVE = "https://drive.google.com/f";
    const mod = await loadContentScript();
    await mod.handleFill(pw, DRIVE);
    await settled();

    // 仅父域命中也直填（08-25 曾强制面板，本 spec 放宽），面板不自动出现
    expect(chrome0.sent.some((c) => c.cmd === "get" && c.id === "m1")).toBe(true);
    expect(pw.value).toBe("g-pass");
    expect(document.getElementById("cipher-chooser")).toBeNull();

    // 经「切换账号」展开的面板保留父域标识；显式选择后仍可重新填充
    const btn = document.querySelector("#cipher-toast button") as HTMLButtonElement;
    const trusted = { isTrusted: true, preventDefault: () => {} } as unknown as MouseEvent;
    (btn.onclick as (e: MouseEvent) => void)!.call(btn, trusted);
    const panel = document.getElementById("cipher-chooser");
    expect(panel).toBeTruthy();
    expect(panel!.textContent).toContain("父域匹配");

    await mod.pickCandidate(REG_M1, pw, DRIVE);
    await settled();
    expect(chrome0.sent.filter((c) => c.cmd === "get").length).toBe(2);
    expect(pw.value).toBe("g-pass");
  });

  it("直填获取失败：透出真实错误且字段保持原样，绝不伪装「已填充」", async () => {
    const chrome0 = installContentChrome({
      search: { ok: true, data: [
        { id: "a", title: "GitHub-alice", username: "alice", url: "https://github.com/login", category: "工作" },
        { id: "b", title: "GitHub-bob", username: "bob", url: "https://github.com/session", category: "工作" },
      ] },
      get: { ok: false, error: "生物验证未通过" },
    });
    const { pw, user } = injectLoginForm();
    const mod = await loadContentScript();
    await mod.handleFill(pw, PAGE);
    await settled();

    // 唯一一次 get（best）失败：如实报错、字段一个都不写、无面板、无成功/切换 toast
    expect(chrome0.sent.filter((c) => c.cmd === "get").length).toBe(1);
    const toast = document.getElementById("cipher-toast");
    expect(toast?.textContent ?? "").toContain("生物验证未通过");
    expect(toast?.textContent ?? "").not.toContain("已填充");
    expect(toast?.textContent ?? "").not.toContain("切换账号");
    expect(document.getElementById("cipher-chooser")).toBeNull();
    expect(pw.value).toBe("");
    expect(user.value).toBe("");
  });

  it("reject：无任何匹配时不渲染面板、不 get，提示未找到", async () => {
    const chrome0 = installContentChrome({
      search: { ok: true, data: [{ id: "p", title: "PayPal", username: "alice", url: "https://paypal.com/login", category: "生活" }] },
      get: { ok: true, data: {} },
    });
    const { pw } = injectLoginForm();
    const mod = await loadContentScript();
    await mod.handleFill(pw, PAGE);
    await settled();

    expect(document.getElementById("cipher-chooser")).toBeNull();
    expect(document.getElementById("cipher-toast")?.textContent ?? "").toContain("未找到匹配的条目");
    expect(chrome0.sent.some((c) => c.cmd === "get")).toBe(false);
  });

  it("pickCandidate 站点不匹配时拒绝填充（最终域名校验）", async () => {
    const chrome0 = installContentChrome({
      search: { ok: true, data: [] },
      get: { ok: true, data: { username: "x", password: "y" } },
    });
    const { pw } = injectLoginForm();
    const mod = await loadContentScript();
    // 页面仍在 github.com，但传入 paypal 候选
    await mod.pickCandidate({ ...REG_M1, url: "https://paypal.com/login", match: "exact" }, pw, PAGE);
    await settled();
    expect(pw.value).toBe("");
    expect(chrome0.sent.some((c) => c.cmd === "get")).toBe(false);
    expect(classifyMatch("https://paypal.com/login", PAGE)).toBe("reject");
  });
});
