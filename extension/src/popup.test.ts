// @vitest-environment jsdom
/**
 * popup 站点优先（context-first）渲染测试。
 * 通过 jsdom 加载 popup.html 骨架 + 桩 chrome API 后动态 import popup 模块，
 * 验证：当前站点标题、exact 候选先于搜索渲染、搜索仍可用、
 * 多候选/父域候选渲染显式选择按钮、reject 永不出现填充按钮。
 */
import { describe, it, expect, vi, beforeEach } from "vitest";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const POPUP_HTML = readFileSync(resolve(process.cwd(), "extension/popup.html"), "utf-8");

/** 取 popup.html 的 body 内容（去掉 script 标签，jsdom 不执行模块脚本） */
function popupBodyHtml(): string {
  const m = /<body>([\s\S]*)<\/body>/.exec(POPUP_HTML);
  if (!m) throw new Error("popup.html 缺少 body");
  return m[1].replace(/<script[\s\S]*?<\/script>/g, "");
}

/** 桩 chrome API：所有回调可按用例编程 */
function installChromeStub(opts: {
  tabUrl: string;
  siteEntries?: any[];
  searchEntries?: (q: string) => any[];
  status?: any;
  getEntry?: any;
  appearanceResp?: any;
  appearanceReject?: boolean;
  appearanceRecheckResp?: any;
  appearanceRecheckReject?: boolean;
}) {
  const calls: { cmd: string; [k: string]: any }[] = [];
  const tabMessages: any[] = [];
  (globalThis as any).chrome = {
    runtime: {
      sendMessage: vi.fn(async (req: any) => {
        calls.push(req);
        if (req.cmd === "appearance") {
          const afterStatus = calls.some((c) => c.cmd === "status");
          if (afterStatus) {
            // status 往返 = 原生桥已建立,此后是 popup 的重查
            if (opts.appearanceRecheckReject) throw new Error("disconnected");
            return opts.appearanceRecheckResp ?? opts.appearanceResp ?? { ok: true, data: { appearance: "light" } };
          }
          if (opts.appearanceReject) throw new Error("disconnected");
          return opts.appearanceResp ?? { ok: true, data: { appearance: "light" } };
        }
        if (req.cmd === "status") {
          return opts.status ?? { ok: true, data: { unlocked: true, count: 3 } };
        }
        if (req.cmd === "search") {
          // 锁定态下 search 与 status 一样返回已锁定错误（与桌面 NM 实际行为一致）
          if (opts.status && opts.status.ok === false) return opts.status;
          const host = new URL(opts.tabUrl).hostname.replace(/^www\./, "");
          if (req.query === host) return { ok: true, data: opts.siteEntries ?? [] };
          return { ok: true, data: opts.searchEntries?.(req.query) ?? [] };
        }
        if (req.cmd === "get") {
          return opts.getEntry ?? { ok: true, data: { username: "alice@example.com", password: "s3cret-pass" } };
        }
        if (req.cmd === "unlock") {
          // 忠于桌面 handle_unlock 真实形状：已解锁/解锁成功 → { ok: true }（data: None）；
          // 仍锁定（取消/失败）→ { ok: false, error: "用户取消了验证" }，按点击时点的 opts.status 判定
          if (opts.status && opts.status.ok === false) return { ok: false, error: "用户取消了验证" };
          return { ok: true };
        }
        return { ok: false, error: "未知命令" };
      }),
    },
    tabs: {
      query: vi.fn(async () => [{ id: 7, url: opts.tabUrl }]),
      sendMessage: vi.fn(async (_tabId: number, msg: any) => {
        tabMessages.push(msg);
      }),
    },
  };
  return { calls, tabMessages };
}

/** 重新加载 popup 模块（vi.resetModules 保证每个用例拿到全新模块状态） */
async function loadPopup() {
  await import("./popup.js");
}

async function settled() {
  await new Promise((r) => setTimeout(r, 20));
}

beforeEach(() => {
  vi.resetModules();
  document.body.innerHTML = popupBodyHtml();
});

describe("popup 站点优先渲染（当前标签页 github.com）", () => {
  it("渲染『当前站点 · github.com』标题，exact 候选先于搜索出现", async () => {
    installChromeStub({
      tabUrl: "https://github.com/login",
      siteEntries: [
        { id: "g1", title: "GitHub", username: "alice@example.com", url: "https://github.com/login", category: "工作" },
      ],
    });
    await loadPopup();
    await settled();

    const heading = document.getElementById("site-heading");
    expect(heading).toBeTruthy();
    expect(heading!.textContent).toContain("当前站点 · github.com");

    const site = document.getElementById("site-results")!;
    const item = site.querySelector(".result-item");
    expect(item).toBeTruthy();
    expect(item!.textContent).toContain("GitHub");
    expect(item!.querySelector(".btn-fill")).toBeTruthy();
  });

  it("全局搜索仍可用：输入关键词渲染搜索结果", async () => {
    installChromeStub({
      tabUrl: "https://github.com/login",
      siteEntries: [],
      searchEntries: (q) => [
        { id: "s1", title: `结果-${q}`, username: "bob", url: "https://example.com/x", category: "生活" },
      ],
    });
    await loadPopup();
    await settled();

    const search = document.getElementById("search") as HTMLInputElement;
    search.value = "git";
    search.dispatchEvent(new Event("input", { bubbles: true }));
    await settled();

    const results = document.getElementById("results")!;
    expect(results.textContent).toContain("结果-git");
  });

  it("多个 exact 候选：渲染显式选择按钮，不自动挑一个", async () => {
    installChromeStub({
      tabUrl: "https://github.com/login",
      siteEntries: [
        { id: "a", title: "GitHub-alice", username: "alice", url: "https://github.com/login", category: "工作" },
        { id: "b", title: "GitHub-bob", username: "bob", url: "https://github.com/session", category: "工作" },
      ],
    });
    await loadPopup();
    await settled();

    const site = document.getElementById("site-results")!;
    const btns = site.querySelectorAll(".btn-fill");
    expect(btns.length).toBe(2);
    expect(site.textContent).toContain("alice");
    expect(site.textContent).toContain("bob");
  });

  it("registrable（父域）候选：渲染带父域标识的显式选择按钮", async () => {
    installChromeStub({
      tabUrl: "https://drive.google.com/f",
      siteEntries: [
        { id: "m1", title: "Google 账号", username: "guser", url: "https://mail.google.com/inbox", category: "工作" },
      ],
    });
    await loadPopup();
    await settled();

    const site = document.getElementById("site-results")!;
    const btn = site.querySelector(".btn-fill") as HTMLButtonElement;
    expect(btn).toBeTruthy();
    expect(btn.textContent).toContain("父域");
  });

  it("reject（站点不匹配）候选：绝不渲染填充按钮", async () => {
    installChromeStub({
      tabUrl: "https://github.com/login",
      siteEntries: [
        { id: "p1", title: "PayPal", username: "alice", url: "https://paypal.com/login", category: "生活" },
      ],
    });
    await loadPopup();
    await settled();

    const site = document.getElementById("site-results")!;
    expect(site.querySelector(".btn-fill")).toBeNull();
    expect(site.textContent).toContain("本站点暂无匹配条目");
  });

  it("点击填充按钮：只向当前标签页发送 username/password", async () => {
    const { calls, tabMessages } = installChromeStub({
      tabUrl: "https://github.com/login",
      siteEntries: [
        { id: "g1", title: "GitHub", username: "alice@example.com", url: "https://github.com/login", category: "工作" },
      ],
    });
    await loadPopup();
    await settled();

    const btn = document.querySelector("#site-results .btn-fill") as HTMLButtonElement;
    btn.click();
    await settled();

    expect(calls.some((c) => c.cmd === "get")).toBe(true);
    expect(tabMessages).toHaveLength(1);
    const msg = tabMessages[0];
    expect(msg.cmd).toBe("fill");
    expect(msg.host).toBe("github.com");
    expect(Object.keys(msg.data).sort()).toEqual(["password", "username"]);
    expect(msg.data.username).toBe("alice@example.com");
    expect(msg.data.password).toBe("s3cret-pass");
  });

  it("锁定态：站点区提示解锁，搜索被禁用", async () => {
    installChromeStub({
      tabUrl: "https://github.com/login",
      siteEntries: [],
      status: { ok: false, error: "保险库已锁定" },
    });
    await loadPopup();
    await settled();

    const search = document.getElementById("search") as HTMLInputElement;
    expect(search.disabled).toBe(true);
    const unlock = document.getElementById("unlock-btn") as HTMLButtonElement;
    expect(unlock.hidden).toBe(false);
    const site = document.getElementById("site-results")!;
    expect(site.textContent).toContain("锁定");
  });

  it("锁定态点击解锁:unlock 消息不带 manual,成功后站点区刷新出候选、搜索恢复", async () => {
    const opts = {
      tabUrl: "https://github.com/login",
      siteEntries: [
        { id: "g1", title: "GitHub", username: "alice@example.com", url: "https://github.com/login", category: "工作" },
      ],
      status: { ok: false, error: "保险库已锁定" } as any,
    };
    const { calls } = installChromeStub(opts);
    await loadPopup();
    await settled();

    expect((document.getElementById("site-results")!).textContent).toContain("锁定");
    expect((document.getElementById("search") as HTMLInputElement).disabled).toBe(true);

    // 先翻转 status 再点击：stub 的 unlock 分支按点击时点的 opts.status 判定
    // （桌面端语义：锁定时 unlock 会失败；模拟「本次解锁成功」须先让库变为已解锁）
    opts.status = { ok: true, data: { unlocked: true, count: 1 } };
    (document.getElementById("unlock-btn") as HTMLButtonElement).click();
    await settled();

    const unlockReq = calls.find((c) => c.cmd === "unlock");
    expect(unlockReq).toBeTruthy();
    expect("manual" in unlockReq!).toBe(false);
    expect((document.getElementById("search") as HTMLInputElement).disabled).toBe(false);
    const site = document.getElementById("site-results")!;
    expect(site.textContent).not.toContain("锁定");
    expect(site.querySelectorAll(".btn-fill").length).toBe(1);
  });

  it("锁定态 popup 解锁失败:status 行透出错误、站点区不刷新", async () => {
    const { calls } = installChromeStub({
      tabUrl: "https://github.com/login",
      siteEntries: [],
      status: { ok: false, error: "保险库已锁定" },
    });
    await loadPopup();
    await settled();

    (document.getElementById("unlock-btn") as HTMLButtonElement).click();
    await settled();

    // 失败分支:status 行如实透出取消错误,不进入「updateStatus + 站点区刷新」成功流程
    expect((document.getElementById("status")!).textContent).toContain("用户取消了验证");
    expect((document.getElementById("site-results")!).textContent).toContain("锁定");
    expect(document.querySelectorAll("#site-results .btn-fill").length).toBe(0);
    // 站点区不刷新:除初始加载外不再发起任何 search
    expect(calls.filter((c) => c.cmd === "search")).toHaveLength(1);
  });

  it("多候选按优先级排序渲染，星标行带 ★ 且 best 在首位", async () => {
    installChromeStub({
      tabUrl: "https://drive.google.com/f",
      siteEntries: [
        { id: "plain", title: "Mail", username: "m@x.com", url: "https://mail.google.com/a", category: "工作", favorite: false, last_used_at: 500 },
        { id: "fav", title: "Docs", username: "d@x.com", url: "https://docs.google.com/b", category: "工作", favorite: true, last_used_at: 1 },
      ],
    });
    await loadPopup();
    await settled();

    const site = document.getElementById("site-results")!;
    const titles = Array.from(site.querySelectorAll(".result-item .title")).map((t) => t.textContent);
    expect(titles).toEqual(["★ Docs", "Mail"]); // 星标(顶级域名规则同级生效:docs 非 root、mail 非 root,favorite 分出高下)
    const btns = site.querySelectorAll(".btn-fill");
    expect(btns.length).toBe(2);
  });

  it("顶级域名条目在同级非星标候选中排首位", async () => {
    installChromeStub({
      tabUrl: "https://drive.google.com/f",
      siteEntries: [
        { id: "mail", title: "Mail", username: "m@x.com", url: "https://mail.google.com/a", category: "工作", last_used_at: 500 },
        { id: "root", title: "Google", username: "r@x.com", url: "https://google.com", category: "工作", last_used_at: 5 },
      ],
    });
    await loadPopup();
    await settled();

    const site = document.getElementById("site-results")!;
    const first = site.querySelector(".result-item .title")!.textContent;
    expect(first).toBe("Google"); // 顶级域名条目优先，尽管 mail 最近使用
  });

  it("注册域回退：首轮按 host 搜索无命中时，二次搜索注册域命中父域条目（与 🔑 路径对齐）", async () => {
    const { calls } = installChromeStub({
      tabUrl: "https://t.example.com/",
      siteEntries: [],
      searchEntries: (q) =>
        q === "example.com"
          ? [{ id: "top", title: "Example", username: "u@example.com", url: "https://example.com/", category: "工作" }]
          : [],
    });
    await loadPopup();
    await settled();

    // 两轮：先 host（t.example.com，子串搜 example.com 条目不中），再注册域（example.com，命中）
    const queries = calls.filter((c) => c.cmd === "search").map((c) => c.query);
    expect(queries).toEqual(["t.example.com", "example.com"]);

    const site = document.getElementById("site-results")!;
    const btn = site.querySelector(".btn-fill") as HTMLButtonElement;
    expect(btn).toBeTruthy();
    expect(btn.textContent).toContain("父域");
  });

  it("registrable 最佳补全:首轮子串命中同域子域条目时,合并注册域搜索后顶级域名条目排首位", async () => {
    // 首轮按 host 搜「t.example.com」:admin.fat.t.example.com 因「fat.t.example.com ⊃ t.example.com」子串命中;
    // example.com 条目只在注册域二次搜索中出现,合并去重后 isDomainRoot 排序应使其居首
    const E_FAT = { id: "fat", title: "Example 管理", username: "admin@example.com", url: "https://admin.fat.t.example.com", category: "工作" };
    installChromeStub({
      tabUrl: "https://t.example.com/login",
      siteEntries: [E_FAT],
      searchEntries: (q) =>
        q === "example.com"
          ? [E_FAT, { id: "top", title: "Example", username: "u@example.com", url: "https://example.com/", category: "工作" }]
          : [],
    });
    await loadPopup();
    await settled();

    const site = document.getElementById("site-results")!;
    const titles = Array.from(site.querySelectorAll(".result-item .title")).map((t) => t.textContent);
    expect(titles).toEqual(["Example", "Example 管理"]); // 顶级域名条目胜出且居首
    expect(site.querySelectorAll(".btn-fill").length).toBe(2);
  });

  it("host 已是注册域时不做重复的二次搜索，仍显示无匹配提示", async () => {
    const { calls } = installChromeStub({
      tabUrl: "https://example.com/login",
      siteEntries: [],
    });
    await loadPopup();
    await settled();

    const queries = calls.filter((c) => c.cmd === "search").map((c) => c.query);
    expect(queries).toEqual(["example.com"]);
    expect(document.getElementById("site-results")!.textContent).toContain("本站点暂无匹配条目");
  });
});

describe("popup 主题跟随桌面亮暗(spec 2026-09-12 §6.1)", () => {
  it("popup 打开首条消息即 appearance(先于 status/search)", async () => {
    const { calls } = installChromeStub({ tabUrl: "https://github.com/login" });
    await loadPopup();
    expect(calls[0]?.cmd).toBe("appearance");
    await settled();
    expect(document.documentElement.dataset.theme).toBe("light");
  });

  it("桌面端暗色 → data-theme 设为 dark", async () => {
    installChromeStub({
      tabUrl: "https://github.com/login",
      appearanceResp: { ok: true, data: { appearance: "dark" } },
    });
    await loadPopup();
    await settled();
    expect(document.documentElement.dataset.theme).toBe("dark");
  });

  it("appearance 查询失败 → 回退亮色,不阻塞后续加载", async () => {
    const { calls } = installChromeStub({
      tabUrl: "https://github.com/login",
      appearanceReject: true,
    });
    await loadPopup();
    await settled();
    expect(document.documentElement.dataset.theme).toBe("light");
    expect(calls.some((c) => c.cmd === "status")).toBe(true); // 后续加载照常
  });

  it("SW 冷启动缓存偏亮:status 建桥后重查纠正为 dark", async () => {
    const { calls } = installChromeStub({
      tabUrl: "https://github.com/login",
      appearanceResp: { ok: true, data: { appearance: "light" } }, // 冷缓存初值
      appearanceRecheckResp: { ok: true, data: { appearance: "dark" } }, // 桥建立后桌面真值
    });
    await loadPopup();
    await settled();
    expect(document.documentElement.dataset.theme).toBe("dark");
    // 首查 + 桥建立后重查,共两次 appearance,status 居中
    expect(calls.filter((c) => c.cmd === "appearance")).toHaveLength(2);
    expect(calls.findIndex((c) => c.cmd === "status")).toBe(1);
  });

  it("主题重查失败保持首查结果,不阻塞加载", async () => {
    const { calls } = installChromeStub({
      tabUrl: "https://github.com/login",
      appearanceRecheckReject: true,
    });
    await loadPopup();
    await settled();
    expect(document.documentElement.dataset.theme).toBe("light");
    expect(calls.some((c) => c.cmd === "status")).toBe(true);
  });
});
