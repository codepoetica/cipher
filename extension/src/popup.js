import { classifyMatch, chooseFill, dedupeById } from "./match-policy.js";
import { normalizeHost, registrableDomain } from "./domain.js";
// 主题先行(spec 2026-09-12 §6.1):MV3 popup CSP 禁内联脚本,无同步取主题路径;
// 模块首条语句即查桌面亮/暗(SW 有内存缓存,命中时毫秒级),在首批渲染前设好 data-theme,避免亮→暗闪变。
// 冷启动首查可能命中陈旧缓存:status 建桥后由 init() 重查纠正,见文件底部初始化。
chrome.runtime
    .sendMessage({ cmd: "appearance" })
    .then((resp) => {
    const a = resp.data?.appearance;
    document.documentElement.dataset.theme = a === "dark" ? "dark" : "light";
})
    .catch(() => {
    document.documentElement.dataset.theme = "light";
});
const statusEl = document.getElementById("status");
const searchEl = document.getElementById("search");
const resultsEl = document.getElementById("results");
const lockBtn = document.getElementById("lock-btn");
const unlockBtn = document.getElementById("unlock-btn");
const siteSectionEl = document.getElementById("current-site");
const siteHeadingEl = document.getElementById("site-heading");
const siteResultsEl = document.getElementById("site-results");
/** 当前活动标签页（启动时捕获，用于站点匹配与搜索结果分级） */
let activeTabUrl = "";
/** 锁定态：显示解锁按钮、禁搜索、清空结果；解锁/未连接时恢复 */
function setLockedUI(locked) {
    unlockBtn.hidden = !locked;
    searchEl.disabled = locked;
    if (locked) {
        searchEl.value = "";
        resultsEl.innerHTML = "";
    }
}
async function updateStatus() {
    const resp = await chrome.runtime.sendMessage({ cmd: "status" });
    if (resp?.ok) {
        const data = resp.data;
        statusEl.textContent = data.unlocked ? `🔓 已解锁 · ${data.count} 条` : "🔒 已锁定";
        statusEl.style.color = data.unlocked ? "#4ade80" : "#ef4444";
        setLockedUI(!data.unlocked);
    }
    else if (resp?.error?.includes("已锁定")) {
        // socket 常驻：锁定态返回明确错误而非连接失败
        statusEl.textContent = "🔒 已锁定";
        statusEl.style.color = "#ef4444";
        setLockedUI(true);
    }
    else {
        statusEl.textContent = "❌ 未连接";
        statusEl.style.color = "#ef4444";
        setLockedUI(false);
    }
}
// 锁定态直接用 Touch ID 解锁:解锁即视为「填充本站」意图,武装 one-shot 授权
// (30s 内下一次 get 免二次确认),并立即刷新站点区让候选直接出现(spec 2026-09-04)
unlockBtn.addEventListener("click", async () => {
    const resp = await chrome.runtime.sendMessage({ cmd: "unlock" });
    if (resp?.ok) {
        await updateStatus();
        await loadCurrentSiteMatches();
        searchEl.focus();
    }
    else {
        statusEl.textContent = `❌ ${resp?.error ?? "解锁失败"}`;
        statusEl.style.color = "#ef4444";
    }
});
async function searchEntries(query) {
    const resp = await chrome.runtime.sendMessage({ cmd: "search", query });
    if (!resp?.ok || !resp.data)
        return [];
    return resp.data;
}
function renderResults(entries) {
    resultsEl.innerHTML = "";
    if (entries.length === 0) {
        resultsEl.innerHTML = '<div class="empty">无匹配条目</div>';
        return;
    }
    for (const e of entries) {
        // 与 content_script 共用同一 match-policy：exact/registrable 才有填充入口，
        // reject（站点不匹配）绝不暴露填充按钮
        const level = activeTabUrl ? classifyMatch(e.url, activeTabUrl) : "reject";
        const div = document.createElement("div");
        div.className = "result-item";
        const info = document.createElement("div");
        info.className = "info";
        const title = document.createElement("div");
        title.className = "title";
        title.textContent = e.title; // F25：textContent 天然转义，杜绝 DOM 注入
        const sub = document.createElement("div");
        sub.className = "sub";
        sub.textContent = e.username + (e.url ? " · " + e.url : "");
        info.appendChild(title);
        info.appendChild(sub);
        div.appendChild(info);
        if (level === "reject") {
            const tag = document.createElement("span");
            tag.className = "mismatch-tag";
            tag.textContent = "站点不匹配";
            div.appendChild(tag);
            resultsEl.appendChild(div);
            continue;
        }
        const btn = document.createElement("button");
        btn.className = "btn-fill";
        btn.type = "button";
        btn.textContent = level === "registrable" ? "父域填充" : "填充";
        btn.addEventListener("click", async (ev) => {
            ev.stopPropagation();
            await fillFromPopup(e, level);
        });
        div.appendChild(btn);
        resultsEl.appendChild(div);
    }
}
/** popup 侧填充：最后一道 hostname 校验后，只向当前标签页发 username/password */
async function fillFromPopup(e, level) {
    const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
    if (!tab?.id)
        return;
    const tabHost = normalizeHost(tab.url ?? "").hostname;
    const entryHost = normalizeHost(e.url).hostname;
    // F22：填充前校验当前页 hostname 与条目 URL hostname 一致（registrable 需注册域一致）
    const hostOk = level === "exact"
        ? !!tabHost && entryHost === tabHost
        : registrableHostMatch(entryHost, tabHost);
    if (!hostOk) {
        statusEl.textContent = "⚠️ 目标站点不匹配，已拒绝填充";
        statusEl.style.color = "#fbbf24";
        return;
    }
    const getResp = await chrome.runtime.sendMessage({ cmd: "get", id: e.id });
    if (getResp?.ok && getResp.data) {
        const d = getResp.data;
        // F28：只发 username/password，不透传 notes/totp_secret/history 等明文
        await chrome.tabs.sendMessage(tab.id, {
            cmd: "fill",
            data: { username: d.username ?? "", password: d.password ?? "" },
            host: tabHost,
        });
    }
}
/** 注册域级一致（跨子域填充的 host 校验，复用 domain.ts 的注册域归一） */
function registrableHostMatch(entryHost, tabHost) {
    if (!entryHost || !tabHost)
        return false;
    return registrableDomain(entryHost) === registrableDomain(tabHost);
}
searchEl.addEventListener("input", async () => {
    const q = searchEl.value.trim();
    // 搜索时让全局结果接管列表；清空后回到站点优先视图
    siteSectionEl.hidden = q.length > 0;
    if (!q) {
        resultsEl.innerHTML = "";
        return;
    }
    const entries = await searchEntries(q);
    renderResults(entries);
});
lockBtn.addEventListener("click", async () => {
    await chrome.runtime.sendMessage({ cmd: "lock" });
    window.close();
});
/** 站点候选行：安全元数据 + 显式填充按钮（fill 决策的统一渲染，按序 best 在首位；reject 不产生任何行） */
function renderCandidateRow(c) {
    const div = document.createElement("div");
    div.className = "result-item";
    const info = document.createElement("div");
    info.className = "info";
    const title = document.createElement("div");
    title.className = "title";
    title.textContent = (c.favorite ? "★ " : "") + c.title; // F25:textContent 天然转义,杜绝 DOM 注入
    const sub = document.createElement("div");
    sub.className = "sub";
    sub.textContent = c.username + (c.url ? " · " + c.url : "");
    info.appendChild(title);
    info.appendChild(sub);
    div.appendChild(info);
    if (c.match === "registrable") {
        const badge = document.createElement("span");
        badge.className = "match-badge";
        badge.textContent = "父域匹配";
        div.appendChild(badge);
    }
    const btn = document.createElement("button");
    btn.className = "btn-fill";
    btn.type = "button";
    btn.textContent = c.match === "registrable" ? "父域填充" : "填充";
    btn.addEventListener("click", async (ev) => {
        ev.stopPropagation();
        await fillFromPopup(c, c.match === "registrable" ? "registrable" : "exact");
    });
    div.appendChild(btn);
    return div;
}
/**
 * 站点优先：启动时按当前标签页域名加载可填充条目。
 * 排序后候选统一渲染（best 在首位），行内 ★ 标识星标；
 * reject → 不出现任何填充入口。锁定/未连接时给出对应提示（fail-closed）。
 */
async function loadCurrentSiteMatches() {
    let url = "";
    try {
        const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
        url = tab?.url ?? "";
    }
    catch {
        url = "";
    }
    activeTabUrl = url;
    const host = normalizeHost(url).hostname;
    if (!/^https?:/i.test(url) || !host) {
        // 非常规页面（chrome:// 等）：不展示站点区，退回全局搜索
        siteSectionEl.hidden = true;
        return;
    }
    siteSectionEl.hidden = false;
    siteHeadingEl.textContent = `当前站点 · ${host}`;
    siteResultsEl.innerHTML = "";
    const resp = await chrome.runtime.sendMessage({ cmd: "search", query: host });
    if (!resp?.ok) {
        const err = resp?.error ?? "";
        const hint = document.createElement("div");
        hint.className = "site-hint";
        hint.textContent = err.includes("已锁定")
            ? "🔒 保险库已锁定，解锁后可填充本站条目"
            : err.includes("断开") || !resp
                ? "未连接密语桌面应用，请启动后重试"
                : `❌ ${err}`;
        siteResultsEl.appendChild(hint);
        return;
    }
    const entries = resp.data ?? [];
    // 智能直填(spec 2026-09-02)：fill 携带排序后全部候选，best 在首位；
    // popup 本就是显式列表点选，渲染行为对用户不变，仅排序 + ★ 标识
    const decision = chooseFill(entries, url);
    const renderFill = (d) => {
        for (const c of d.candidates) {
            siteResultsEl.appendChild(renderCandidateRow(c));
        }
    };
    const pageReg = registrableDomain(host);
    // exact(tier1–3)恒胜 registrable,首轮即可渲染;registrable 最佳只是「目前最佳」——
    // 桌面搜索是子串匹配,首轮按 host 搜可能命中同注册域的深层子域条目
    // (如 t.example.com 页:fat.t.example.com ⊃ t.example.com),而排序更高的顶级域名条目
    // 只在注册域二次搜索中出现,须合并两轮结果后再渲染(与页面内 🔑 路径一致)
    if (!(decision.kind === "fill" && decision.best.match === "exact") && pageReg !== host) {
        const resp2 = await chrome.runtime.sendMessage({ cmd: "search", query: pageReg });
        if (!resp2?.ok) {
            if (decision.kind === "fill") {
                renderFill(decision); // 已有合法候选,不让二次搜索失败拦住渲染
                return;
            }
            const hint = document.createElement("div");
            hint.className = "site-hint";
            hint.textContent = `❌ ${resp2?.error ?? "搜索失败"}`;
            siteResultsEl.appendChild(hint);
            return;
        }
        const decision2 = chooseFill(dedupeById([entries, resp2.data ?? []]), url);
        if (decision2.kind === "fill") {
            renderFill(decision2);
            return;
        }
    }
    else if (decision.kind === "fill") {
        renderFill(decision);
        return;
    }
    // reject：本站无匹配，引导使用全局搜索，不出现填充按钮
    const hint = document.createElement("div");
    hint.className = "site-hint";
    hint.textContent = "本站点暂无匹配条目，可使用下方搜索全部条目";
    siteResultsEl.appendChild(hint);
}
// 初始化;status 往返即原生桥建立完成后重查一次主题(spec 2026-09-12 §6.1 终审 I-1):
// SW 冷启动时首条 appearance 只能命中初值缓存(可能偏亮),桥建立后重查拿桌面真值,
// 与当前不一致才翻转;失败静默保持现状——首查已即时回包,popup 仍不被桥状态阻塞。
async function init() {
    await updateStatus();
    try {
        const resp = await chrome.runtime.sendMessage({ cmd: "appearance" });
        const a = resp.data?.appearance;
        if (a === "dark" || a === "light")
            document.documentElement.dataset.theme = a;
    }
    catch {
        // 重查失败保持当前主题
    }
    // specular 悬停反光(spec 2026-09-12 liquid-glass-v2 §4.3):与桌面 Svelte action 等价的内联实现;
    // reduced-motion 时不挂监听(popup 无静态顶光层,opacity 恒 0);
    // matchMedia 缺失(如组件测试的 DOM 环境)按未开启处理,不可抛错——与 src/lib/specular.ts 同语义。
    const header = document.querySelector(".header");
    if (header &&
        !(typeof window.matchMedia === "function" &&
            window.matchMedia("(prefers-reduced-motion: reduce)").matches)) {
        let raf = 0;
        header.addEventListener("pointerenter", () => header.style.setProperty("--spec-on", "1"));
        header.addEventListener("pointermove", (e) => {
            if (raf)
                return;
            raf = requestAnimationFrame(() => {
                raf = 0;
                const r = header.getBoundingClientRect();
                header.style.setProperty("--spec-x", `${e.clientX - r.left}px`);
                header.style.setProperty("--spec-y", `${e.clientY - r.top}px`);
            });
        });
        header.addEventListener("pointerleave", () => {
            header.style.setProperty("--spec-on", "0");
            header.style.setProperty("--spec-x", "50%");
            header.style.setProperty("--spec-y", "32%");
        });
    }
}
init();
loadCurrentSiteMatches();
