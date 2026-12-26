import { normalizeHost, registrableDomain } from "./domain.js";
import { chooseFill, classifyMatch, dedupeById, planSaveAction, type FillDecision, type SafeCandidate } from "./match-policy.js";
import { classifyStatus, CONN_COPY, ExtEntry, type NmRequest, type NmResponse } from "./types.js";

/** 切换 toast 展示时长(spec 2026-09-02 §3:8s,给用户留出点击切换的时间;错误 toast 2.5s 不变) */
export const TOAST_SWITCH_MS = 8000;

/** 检测到页面中的密码输入框 */
function findPasswordField(): HTMLInputElement | null {
  return document.querySelector('input[type="password"]');
}

/** 找到用户名输入框（在 password 框附近；无 form 的 div 布局站点退到全文档） */
function findUsernameField(pwField: HTMLInputElement): HTMLInputElement | null {
  // 优先密码框所在 form；dangdang 等 div 布局页面无 <form>，退到全文档
  const scopes: Array<ParentNode | null> = [pwField.closest("form"), document];
  const selector =
    'input[type="text"], input[type="email"], input[type="tel"], input[name="username"], input[name="email"], input[name="login"], input[name="txt_username"]';
  for (const scope of scopes) {
    if (!scope) continue;
    const inputs = scope.querySelectorAll<HTMLInputElement>(selector);
    // 优先按 name/id/placeholder 语义挑，避免全文档回退时命中搜索框
    for (const inp of inputs) {
      if (inp === pwField || inp.type === "hidden") continue;
      const hint = `${inp.name} ${inp.id} ${inp.placeholder}`.toLowerCase();
      if (/user|login|account|email|mobile|phone|txt_username|用户名|账号|邮箱|手机/.test(hint)) return inp;
    }
    for (const inp of inputs) {
      if (inp !== pwField && inp.type !== "hidden") return inp;
    }
  }
  return null;
}

/** 注入填充按钮 */
let fillBtn: HTMLButtonElement | null = null;

function injectFillButton(pwField: HTMLInputElement) {
  if (fillBtn) return;
  fillBtn = document.createElement("button");
  fillBtn.textContent = "🔑";
  fillBtn.title = "使用 Cipher 填充密码";
  fillBtn.style.cssText = `
    position: absolute; right: 4px; top: 50%; transform: translateY(-50%);
    border: none; background: transparent; cursor: pointer;
    font-size: 18px; z-index: 9999; padding: 2px; line-height: 1;
  `;
  // 按钮注入点可能在真实 <form> 内，默认 type 是 submit，点击会连带提交表单把页面导航走（163 邮箱白屏即此）。
  // 显式 type=button + preventDefault 双保险，让点击只做填充。
  fillBtn.type = "button";
  fillBtn.onclick = (e: MouseEvent) => {
    // 页面脚本可读 DOM 里的按钮并合成 click()；isTrusted 为 false 的合成事件一律忽略，
    // 保证填充只来自用户真实点击，杜绝页面自动调起填充。
    if (!e.isTrusted) return;
    e.preventDefault();
    void handleFill(pwField);
  };

  const wrapper = pwField.parentElement;
  if (wrapper) {
    wrapper.style.position = "relative";
    wrapper.appendChild(fillBtn);
  }
}

/** toast 基础样式(showToast 与 showSwitchToast 共用) */
function showToastCss(): string {
  return "position:fixed;bottom:24px;left:50%;transform:translateX(-50%);background:#0e0f1a;color:#eceef7;padding:10px 16px;border-radius:10px;border:1px solid #7c6cff;font-size:13px;z-index:99999;box-shadow:0 4px 20px rgba(0,0,0,.4);white-space:nowrap";
}

/** 页面内轻提示：让点击 🔑 无结果时有反馈，而不是静默无反应 */
function showToast(msg: string) {
  let el = document.getElementById("cipher-toast") as HTMLDivElement | null;
  if (!el) {
    el = document.createElement("div");
    el.id = "cipher-toast";
    el.style.cssText = showToastCss();
    document.body.appendChild(el);
  }
  el.textContent = msg;
  el.style.display = "block";
  clearTimeout((el as any)._t);
  (el as any)._t = setTimeout(() => (el!.style.display = "none"), 2500);
}

// ---------- 可交互状态条：锁定（失败回退：解锁并继续重试）/ 未连接（引导启动桌面应用） ----------

let statusChip: HTMLDivElement | null = null;

function clearStatusChip() {
  statusChip?.remove();
  statusChip = null;
}

/**
 * 渲染连接状态条。locked 提供唯一动作「解锁并继续」（一次生物解锁 = 解锁 + 本次填充授权）；
 * disconnected 提示启动桌面应用，连接恢复（SW 广播 nm-reconnected）后自动重试。
 */
function showStatusChip(state: "locked" | "disconnected", onUnlockContinue: (() => void) | null) {
  clearStatusChip();
  const chip = document.createElement("div");
  chip.id = "cipher-status-chip";
  chip.style.cssText =
    "position:fixed;bottom:60px;left:50%;transform:translateX(-50%);background:#0e0f1a;color:#eceef7;padding:10px 14px;border-radius:10px;border:1px solid #7c6cff;font-size:13px;z-index:99999;box-shadow:0 4px 20px rgba(0,0,0,.4);display:flex;align-items:center;gap:10px";
  const copy = CONN_COPY[state];
  const label = document.createElement("span");
  label.textContent = state === "locked" ? `🔒 ${copy.label}` : `📴 ${copy.label} · ${copy.hint}`;
  chip.appendChild(label);

  if (state === "locked" && onUnlockContinue) {
    const btn = document.createElement("button");
    btn.type = "button"; // 防 chip 意外落入表单触发提交
    btn.textContent = copy.action ?? "解锁并继续";
    btn.style.cssText =
      "border:none;background:#7c6cff;color:#fff;border-radius:6px;padding:4px 10px;font-size:12px;cursor:pointer";
    btn.onclick = (e: MouseEvent) => {
      // 只响应可信用户点击：页面脚本合成 click 不得触发解锁授权
      if (!e.isTrusted) return;
      e.preventDefault();
      onUnlockContinue();
    };
    chip.appendChild(btn);
  }
  document.body.appendChild(chip);
  statusChip = chip;
}

// ---------- 页面内候选选择面板（chooser：仅经切换 toast 到达，由用户显式选择） ----------

let chooserPanel: HTMLDivElement | null = null;

function clearChooserPanel() {
  chooserPanel?.remove();
  chooserPanel = null;
}

function renderInPageChooser(candidates: SafeCandidate[], pwField: HTMLInputElement) {
  clearChooserPanel();
  const panel = document.createElement("div");
  panel.id = "cipher-chooser";
  panel.style.cssText =
    "position:fixed;bottom:60px;left:50%;transform:translateX(-50%);background:#0e0f1a;color:#eceef7;padding:12px 14px;border-radius:12px;border:1px solid #7c6cff;font-size:13px;z-index:99999;box-shadow:0 4px 20px rgba(0,0,0,.4);min-width:260px;max-width:340px";
  const title = document.createElement("div");
  title.textContent = "选择要填充的条目";
  title.style.cssText = "font-weight:600;margin-bottom:8px;color:#fff";
  panel.appendChild(title);

  for (const c of candidates) {
    const row = document.createElement("div");
    row.style.cssText = "display:flex;align-items:center;gap:8px;padding:6px 0;border-bottom:1px solid #26273a";
    const info = document.createElement("div");
    info.style.cssText = "flex:1;min-width:0";
    const t = document.createElement("div");
    t.textContent = (c.favorite ? "★ " : "") + c.title; // textContent 天然转义，杜绝 DOM 注入
    t.style.cssText = "font-weight:500;color:#fff;overflow:hidden;text-overflow:ellipsis;white-space:nowrap";
    const s = document.createElement("div");
    s.textContent = c.match === "registrable" ? `${c.username} · 父域匹配` : c.username;
    s.style.cssText = "font-size:11px;color:#9aa0b4";
    info.appendChild(t);
    info.appendChild(s);
    row.appendChild(info);
    const pick = document.createElement("button");
    pick.type = "button"; // 面板可能在表单 DOM 内，绝不能连带提交
    pick.className = "pick";
    pick.textContent = "选择";
    pick.style.cssText =
      "border:none;background:#7c6cff;color:#fff;border-radius:6px;padding:4px 10px;font-size:12px;cursor:pointer";
    pick.onclick = (e: MouseEvent) => {
      if (!e.isTrusted) return; // 合成点击不得触发取明文
      e.preventDefault();
      void pickCandidate(c, pwField);
    };
    row.appendChild(pick);
    panel.appendChild(row);
  }

  const cancel = document.createElement("button");
  cancel.type = "button";
  cancel.textContent = "取消";
  cancel.style.cssText =
    "margin-top:8px;border:none;background:transparent;color:#9aa0b4;border-radius:6px;padding:4px 10px;font-size:12px;cursor:pointer";
  cancel.onclick = (e: MouseEvent) => {
    if (!e.isTrusted) return;
    clearChooserPanel();
  };
  panel.appendChild(cancel);

  document.body.appendChild(panel);
  chooserPanel = panel;
}

/**
 * 用户在页面内选择面板确认某一候选后取明文并填充。
 * 最后一道防线：候选与当前页重新做匹配分级，不匹配（页面已导航/被篡改）立即拒绝；
 * 任何非成功（锁定、验证取消、条目不存在）都清空临时候选且字段保持原样。
 */
export async function pickCandidate(c: SafeCandidate, pwField: HTMLInputElement, pageUrl = window.location.href) {
  if (classifyMatch(c.url, pageUrl) === "reject") {
    clearChooserPanel();
    showToast("⚠️ 目标站点不匹配，已拒绝填充");
    return;
  }
  const resp: NmResponse | undefined = await chrome.runtime.sendMessage({ cmd: "get", id: c.id }).catch(() => undefined);
  if (!resp?.ok || !resp.data) {
    // fail-closed：清空临时候选，透出真实错误
    clearChooserPanel();
    showToast(`❌ ${resp?.error ?? "获取条目失败"}`);
    return;
  }
  clearChooserPanel();
  fillFields(resp.data as { username?: string; password?: string }, pwField);
}

/** 把 username/password 写入字段（只写这两个值，其余明文一律不进页面） */
function fillFields(full: { username?: string; password?: string }, pwField: HTMLInputElement) {
  const usernameField = findUsernameField(pwField);
  if (usernameField && full.username != null) {
    usernameField.value = full.username;
    usernameField.setAttribute("autocomplete", "username");
    usernameField.dispatchEvent(new Event("input", { bubbles: true }));
  }
  if (full.password != null) {
    pwField.value = full.password;
    pwField.setAttribute("autocomplete", "current-password");
    pwField.dispatchEvent(new Event("input", { bubbles: true }));
  }
}

/** 取明文并填充;返回 null 表示成功,否则为需透出的错误文案(取数失败绝不静默) */
async function fillEntry(entry: SafeCandidate, pwField: HTMLInputElement): Promise<string | null> {
  // 获取完整条目（含密码）
  const resp: NmResponse | undefined = await chrome.runtime.sendMessage({ cmd: "get", id: entry.id }).catch(() => undefined);
  if (!resp?.ok || !resp.data) return resp?.error ?? "获取条目失败";

  const full = resp.data as any;
  fillFields({ username: full.username, password: full.password }, pwField);

  // 填充后尽快释放 JS 侧明文引用（DOM 里的值由表单生命周期管理，不应清除）
  full.password = "";
  resp.data = null;
  return null;
}

/** 智能直填(spec 2026-09-02 §3):填最佳候选,toast 提供「切换账号」;面板只经切换到达 */
async function fillWithSwitch(decision: Extract<FillDecision, { kind: "fill" }>, pwField: HTMLInputElement) {
  const err = await fillEntry(decision.best, pwField);
  if (err) {
    // fail-closed:直填取明文失败必须如实报错且字段保持原样,绝不伪装「已填充」
    showToast(`❌ ${err}`);
    return;
  }
  showSwitchToast(decision, pwField);
}

/** 直填成功 toast:「✅ 已填充 {标题} [切换账号]」,TOAST_SWITCH_MS 后自动消失 */
function showSwitchToast(decision: Extract<FillDecision, { kind: "fill" }>, pwField: HTMLInputElement) {
  let el = document.getElementById("cipher-toast") as HTMLDivElement | null;
  if (!el) {
    el = document.createElement("div");
    el.id = "cipher-toast";
    el.style.cssText = showToastCss();
    document.body.appendChild(el);
  }
  el.textContent = "";
  el.style.display = "flex";
  el.style.gap = "8px";
  el.style.alignItems = "center";
  const label = document.createElement("span");
  label.textContent = `✅ 已填充 ${decision.best.title}`;
  el.appendChild(label);
  const sw = document.createElement("button");
  sw.type = "button"; // 面板可能在表单 DOM 内,绝不能连带提交
  sw.textContent = "切换账号";
  sw.style.cssText =
    "border:none;background:#7c6cff;color:#fff;border-radius:6px;padding:3px 8px;font-size:12px;cursor:pointer";
  sw.onclick = (e: MouseEvent) => {
    if (!e.isTrusted) return; // 合成点击不得触发展开(与全局 isTrusted 纪律一致)
    e.preventDefault();
    renderInPageChooser(decision.candidates, pwField);
    el!.style.display = "none";
  };
  el.appendChild(sw);
  clearTimeout((el as any)._t);
  (el as any)._t = setTimeout(() => (el!.style.display = "none"), TOAST_SWITCH_MS);
}

/** 上一次填充尝试（连接恢复后不刷新页面自动重试；以 retry 语义重放，锁定时不自动弹解锁） */
let lastFillAttempt: (() => void) | null = null;

/**
 * 填充主流程：搜索 → 智能直填（最佳候选 + 可切换 toast）/ 无匹配 toast / 状态条引导。
 * pageUrl 参数默认取当前页（测试注入显式值；生产一律 window.location.href）。
 * source 标记手势来源：gesture=本交互内真实点击发起（🔑 / chip 重试 / 解锁成功后的续跑）；
 * retry=nm-reconnected 广播触发的陈旧重试（无手势近邻性，锁定时绝不自动弹解锁）。
 */
export async function handleFill(pwField: HTMLInputElement, pageUrlArg?: string) {
  const pageUrl = pageUrlArg ?? window.location.href;
  const pageHost = normalizeHost(pageUrl).hostname;
  if (!pageHost) return;
  await runFillAttempt(pwField, pageUrl, pageHost, "gesture");
}

async function runFillAttempt(pwField: HTMLInputElement, pageUrl: string, pageHost: string, source: "gesture" | "retry") {
  lastFillAttempt = () => void runFillAttempt(pwField, pageUrl, pageHost, "retry");

  const resp: NmResponse | undefined = await chrome.runtime
    .sendMessage({ cmd: "search", query: pageHost })
    .catch(() => undefined);
  const conn = classifyStatus(resp);
  if (conn === "locked") {
    if (source === "gesture") {
      // 锁定态(spec 2026-09-04):🔑 点击本身已是 isTrusted 校验的填充意图,手势近邻性成立
      // (解锁只由本交互内的真实点击发起),直接弹生物解锁——一次验证同时完成解锁与本次填充授权;
      // 失败/取消由 unlockAndContinue 回退为状态条重试
      await unlockAndContinue(pwField, pageUrl);
    } else {
      // 陈旧重试(分钟/小时前的填充尝试,如桌面应用重启后的 nm-reconnected 广播)无手势近邻性,
      // 绝不自动弹解锁(spec 2026-09-04 §2/§9;终审 Important #1):回退状态条,
      // 由用户显式点击「解锁并继续」(chip 按钮自带 isTrusted 校验)再发起解锁
      showStatusChip("locked", () => void unlockAndContinue(pwField, pageUrl));
    }
    return;
  }
  if (conn === "disconnected") {
    showStatusChip("disconnected", null);
    return;
  }
  clearStatusChip();

  const candidates = ((resp as NmResponse).data as ExtEntry[]) ?? [];
  // 智能直填(spec 2026-09-02,与 popup 共用同一 match-policy):
  // 最佳候选直接填 + toast 可切换;不再自动弹选择面板。
  // exact(tier1–3)恒胜 registrable,可直接定论;registrable 最佳只是「目前最佳」——
  // 桌面搜索是子串匹配,首轮按 host 搜可能命中同注册域的深层子域条目
  // (如 t.example.com 页:fat.t.example.com ⊃ t.example.com),而排序更高的顶级域名条目
  // 只在注册域二次搜索中出现,须合并两轮结果后再决策
  const decision = chooseFill(candidates, pageUrl);
  if (decision.kind === "fill" && decision.best.match === "exact") {
    return fillWithSwitch(decision, pwField);
  }

  // 注册域二次搜索:reject 回退 + registrable 最佳补全,两轮结果按 id 去重合并
  const pageReg = registrableDomain(pageHost);
  const resp2: NmResponse | undefined = await chrome.runtime
    .sendMessage({ cmd: "search", query: pageReg })
    .catch(() => undefined);
  if (resp2 && !resp2.ok) {
    if (decision.kind === "fill") return fillWithSwitch(decision, pwField); // 已有合法候选,不让二次搜索失败拦住填充
    // 二次搜索自身失败时透出真实错误，别伪装成「无匹配」
    showToast(`❌ ${resp2.error ?? "搜索失败"}`);
    return;
  }
  const decision2 = chooseFill(dedupeById([candidates, ((resp2?.data as ExtEntry[]) ?? [])]), pageUrl);
  if (decision2.kind === "fill") return fillWithSwitch(decision2, pwField);
  showToast("未找到匹配的条目");
}

/**
 * 锁定态直接解锁(spec 2026-09-04):🔑 点击本身已是填充意图,一次生物解锁完成
 * 「解锁 + 武装 one-shot 填充授权」,成功后立即重试搜索并继续本次填充;
 * 失败/取消回退为「解锁并继续」状态条 + toast,保留显式重试入口。
 * 调用前提:必须由本交互内的真实点击发起(🔑 handler / chip 按钮,均经 isTrusted 校验);
 * 陈旧重试不进此函数,由 runFillAttempt 的 retry 分支回退状态条。
 */
export async function unlockAndContinue(pwField: HTMLInputElement, pageUrlArg?: string) {
  const pageUrl = pageUrlArg ?? window.location.href;
  const pageHost = normalizeHost(pageUrl).hostname;
  if (!pageHost) return;
  const u: NmResponse | undefined = await chrome.runtime.sendMessage({ cmd: "unlock" }).catch(() => undefined);
  if (!u?.ok) {
    showStatusChip("locked", () => void unlockAndContinue(pwField, pageUrl));
    showToast(`❌ ${u?.error ?? "解锁失败"}`);
    return;
  }
  clearStatusChip();
  await runFillAttempt(pwField, pageUrl, pageHost, "gesture"); // 解锁成功续跑仍在本交互内(手势近邻)
}

// ---------- 聚焦候选下拉：聚焦用户名/密码框时列出该站候选，点击才填充（绝不自动填） ----------

let focusDropdown: HTMLDivElement | null = null;
let focusDebounce: ReturnType<typeof setTimeout> | null = null;
/** 当前触发下拉的字段：focusin 后防抖窗口内失焦/换框时作废在途搜索 */
let focusField: HTMLInputElement | null = null;

function clearFocusDropdown() {
  focusDropdown?.remove();
  focusDropdown = null;
}

/** 收集下拉要展示的候选：exact + registrable 合并去重，只含安全元数据 */
function collectCandidates(entries: ExtEntry[], pageUrl: string): SafeCandidate[] {
  if (!entries?.length) return [];
  const out: SafeCandidate[] = [];
  for (const e of entries) {
    const match = classifyMatch(e.url, pageUrl);
    if (match !== "reject") {
      // favorite/lastUsedAt 兜底与 match-policy.toSafe 一致(旧桌面端不下发时缺省)
      out.push({ id: e.id, title: e.title, username: e.username, url: e.url, category: e.category, favorite: e.favorite ?? false, lastUsedAt: e.last_used_at ?? 0, match });
    }
  }
  return out;
}

/** 聚焦的目标框：密码框；或邻近有密码框的用户名类框（避免搜索框等噪音） */
function isFillTarget(el: Element | null): el is HTMLInputElement {
  if (!(el instanceof HTMLInputElement)) return false;
  if (el.type === "password") return true;
  if (!/user|login|account|email|mail|mobile|phone|用户名|账号|邮箱|手机/i.test(`${el.name} ${el.id} ${el.placeholder}`)) {
    return false;
  }
  // 用户名框需与密码框同域（所在 form 或全文档），才算登录场景
  return !!el.closest("form")?.querySelector('input[type="password"]') || !!document.querySelector('input[type="password"]');
}

/** 渲染贴近字段下方的候选下拉（fixed 定位、钳制视口）；空候选直接收起不弹 */
function renderFocusDropdown(field: HTMLInputElement, candidates: SafeCandidate[], state: "unlocked" | "locked") {
  clearFocusDropdown();
  const panel = document.createElement("div");
  panel.id = "cipher-focus-dropdown";
  const rect = field.getBoundingClientRect();
  const panelW = 300;
  const left = Math.min(Math.max(8, rect.left), window.innerWidth - panelW - 8);
  const below = rect.bottom + 6;
  const above = rect.top - 6;
  const flipUp = below + 260 > window.innerHeight;
  panel.style.cssText = `
    position:fixed;z-index:99999;background:#0e0f1a;color:#eceef7;border:1px solid #7c6cff;
    border-radius:10px;box-shadow:0 4px 20px rgba(0,0,0,.4);font-size:13px;
    min-width:${panelW}px;max-width:${panelW}px;max-height:260px;overflow-y:auto;padding:6px;
    ${flipUp ? `bottom:${Math.max(8, window.innerHeight - above)}px;` : `top:${below}px;`}left:${left}px;
  `;

  if (state === "locked") {
    const row = document.createElement("div");
    row.style.cssText = "display:flex;align-items:center;justify-content:space-between;gap:10px;padding:8px 10px;color:#9aa0b4";
    const label = document.createElement("span");
    label.textContent = "🔒 保险库已锁定";
    const btn = document.createElement("button");
    btn.type = "button";
    btn.textContent = "解锁并继续";
    btn.style.cssText = "border:none;background:#7c6cff;color:#fff;border-radius:6px;padding:4px 10px;font-size:12px;cursor:pointer";
    btn.onclick = (e: MouseEvent) => {
      if (!e.isTrusted) return;
      e.preventDefault();
      void (async () => {
        const u: NmResponse | undefined = await chrome.runtime.sendMessage({ cmd: "unlock" }).catch(() => undefined);
        if (!u?.ok) {
          clearFocusDropdown();
          showToast(`❌ ${u?.error ?? "解锁失败"}`);
          return;
        }
        await openFocusDropdown(field); // 解锁成功后重新搜索并弹候选
      })();
    };
    row.append(label, btn);
    panel.appendChild(row);
  } else {
    for (const c of candidates) {
      const row = document.createElement("div");
      row.style.cssText = "display:flex;align-items:center;gap:8px;padding:8px 10px;cursor:pointer;border-radius:6px";
      row.onmouseenter = () => (row.style.background = "rgba(124,108,255,.14)");
      row.onmouseleave = () => (row.style.background = "transparent");
      const info = document.createElement("div");
      info.style.cssText = "flex:1;min-width:0";
      const t = document.createElement("div");
      t.textContent = c.title; // textContent 天然转义，杜绝 DOM 注入
      t.style.cssText = "font-weight:500;color:#fff;overflow:hidden;text-overflow:ellipsis;white-space:nowrap";
      const s = document.createElement("div");
      s.textContent = c.match === "registrable" ? `${c.username || "无用户名"} · 父域匹配` : c.username || "无用户名";
      s.style.cssText = "font-size:11px;color:#9aa0b4;overflow:hidden;text-overflow:ellipsis;white-space:nowrap";
      info.append(t, s);
      row.appendChild(info);
      // mousedown（先于 blur/焦点转移）：用户真实按下即填充，随后下拉随失焦收起
      row.addEventListener("mousedown", (e: MouseEvent) => {
        if (!e.isTrusted) return;
        e.preventDefault();
        void pickCandidate(c, field);
      });
      panel.appendChild(row);
    }
  }
  document.body.appendChild(panel);
  focusDropdown = panel;
}

/**
 * 聚焦触发：150ms 防抖后搜索当前站并弹候选下拉。只展示、不自动填。
 * 与 handleFill（🔑 按钮，唯一 exact 直接填）语义互补：聚焦路径始终让用户显式点选。
 */
export async function openFocusDropdown(field: HTMLInputElement, pageUrlArg?: string) {
  // focusField 为 null 时是直接调用（测试/手动入口），放行；非 null 表示防抖窗口内换框，作废旧搜索
  if (focusField !== null && focusField !== field) return;
  focusField = field;
  const pageUrl = pageUrlArg ?? window.location.href;
  const pageHost = normalizeHost(pageUrl).hostname;
  if (!pageHost) return;
  const resp: NmResponse | undefined = await chrome.runtime
    .sendMessage({ cmd: "search", query: pageHost })
    .catch(() => undefined);
  const conn = classifyStatus(resp);
  if (conn === "disconnected") return; // 无桌面端：保持静默，不弹空下拉
  if (conn === "locked") {
    renderFocusDropdown(field, [], "locked");
    return;
  }
  // 首轮 host 搜索 + 注册域回退合并（与 runFillAttempt 的二级回退一致）
  let merged = ((resp?.data as ExtEntry[]) ?? []);
  const pageReg = registrableDomain(pageHost);
  if (pageReg && pageReg !== pageHost) {
    const resp2: NmResponse | undefined = await chrome.runtime
      .sendMessage({ cmd: "search", query: pageReg })
      .catch(() => undefined);
    if (resp2?.ok) {
      const more = (resp2.data as ExtEntry[]) ?? [];
      const seen = new Set(merged.map((m) => m.id));
      merged = [...merged, ...more.filter((m) => !seen.has(m.id))];
    }
  }
  const candidates = collectCandidates(merged, pageUrl);
  if (candidates.length === 0) {
    clearFocusDropdown();
    return;
  }
  renderFocusDropdown(field, candidates, "unlocked");
}

function onFocusIn(e: Event) {
  const target = e.target as Element | null;
  if (!isFillTarget(target)) return;
  const field = target;
  focusField = field;
  if (focusDebounce) clearTimeout(focusDebounce);
  focusDebounce = setTimeout(() => void openFocusDropdown(field), 150);
}

function onFocusOut() {
  // 焦点移入下拉内部（候选行）时不收起；移出则收起。setTimeout(0) 让 activeElement 先落定
  setTimeout(() => {
    if (focusDropdown?.contains(document.activeElement)) return;
    clearFocusDropdown();
  }, 0);
}

function onKeyDown(e: KeyboardEvent) {
  if (e.key === "Escape") clearFocusDropdown();
}

// ---------- 提交捕获与保存确认：只在用户可信提交后询问一次，绝不自动入库 ----------

/** 待保存候选：只存活于提示条展示期间（内存变量，绝不写入 DOM / storage） */
interface PendingSave {
  host: string;
  username: string;
  password: string;
}
let pendingSave: PendingSave | null = null;

let savePromptEl: HTMLDivElement | null = null;

function clearSavePrompt() {
  savePromptEl?.remove();
  savePromptEl = null;
  pendingSave = null; // 明文候选随提示一并释放
}

/**
 * 改密表单里挑「新密码」框的启发式（按优先级，注释即规格、测试锁行为）：
 * 1) autocomplete="new-password" 的已填框优先（标准信号）；
 * 2) name/id/placeholder 含 new|repeat|confirm|再次|确认|新密码 提示；
 * 3) 多个已填密码框取最后一个（改密表单惯例：当前密码在前、新密码在后）；
 * 仅一个则直接取。改密场景绝不把「当前密码」当新密码保存。
 */
function findNewPasswordField(pwInputs: HTMLInputElement[]): HTMLInputElement | null {
  const filled = pwInputs.filter((i) => i.value);
  if (filled.length === 0) return null;
  const byAttr = filled.find((i) => i.getAttribute("autocomplete") === "new-password");
  if (byAttr) return byAttr;
  const hint = /new|repeat|confirm|再次|确认|新密码/i;
  const byHint = filled.find((i) => hint.test(`${i.name} ${i.id} ${i.placeholder}`));
  if (byHint) return byHint;
  return filled[filled.length - 1];
}

/**
 * 表单提交后的保存询问入口（submit 捕获监听器在 isTrusted 校验后调用）。
 * fail-closed：无密码框 / 密码为空 / 页面域不可解析 / 桌面端未连接或锁定，一律不询问、不入库。
 *
 * 候选生命周期边界（有意设计，不假支持）：明文候选只存活于本页面的提示条展示期间，
 * pagehide 即清空；整页跳转型登录站提交后提示条随导航消失——跨导航缓存明文属全局约束红线，
 * 因此该场景不支持保存询问（AJAX/SPA 登录为主流形态）。SW 通道同样在断连时拒绝 save，
 * 明文不会被缓存到重连后补发（见 service_worker.ts）。
 */
export async function offerSave(scope: ParentNode, originArg?: string) {
  const pageUrl = originArg ?? window.location.href;
  let origin = "";
  try {
    origin = new URL(pageUrl).origin;
  } catch {
    return; // URL 不可解析：什么都不问、什么都不存
  }
  if (!origin || origin === "null") return;

  const pwInputs = Array.from(scope.querySelectorAll<HTMLInputElement>('input[type="password"]'));
  if (pwInputs.length === 0) return; // 无密码框：非登录提交
  const pwField = findNewPasswordField(pwInputs); // 可能为 null：有框但全空
  const password = pwField?.value ?? "";
  if (!password) {
    clearSavePrompt(); // 空密码不入库；顺带清掉上一轮残留候选
    return;
  }
  const username = findUsernameField(pwInputs[0])?.value?.trim() ?? "";

  // 先取该站已有安全元数据决定文案；连接异常/锁定时不打断用户也不发起保存
  const resp: NmResponse | undefined = await chrome.runtime
    .sendMessage({ cmd: "search", query: normalizeHost(origin).hostname })
    .catch(() => undefined);
  if (!resp?.ok) return;
  const candidates = ((resp as NmResponse).data as ExtEntry[]) ?? [];
  const plan = planSaveAction(candidates, origin, username);

  pendingSave = { host: origin, username, password };
  renderSavePrompt(plan.kind === "update");
}

/** 提示条文案与动作由「更新 / 新建」二态决定；按钮一律 type=button 且只响应可信点击 */
function renderSavePrompt(isUpdate: boolean) {
  clearSavePromptElOnly();
  const bar = document.createElement("div");
  bar.id = "cipher-save-prompt";
  bar.style.cssText =
    "position:fixed;bottom:60px;left:50%;transform:translateX(-50%);background:#0e0f1a;color:#eceef7;padding:10px 14px;border-radius:10px;border:1px solid #7c6cff;font-size:13px;z-index:99999;box-shadow:0 4px 20px rgba(0,0,0,.4);display:flex;align-items:center;gap:10px";
  const label = document.createElement("span");
  label.textContent = isUpdate ? "🔑 该站点已有条目，更新密码？" : "🔑 将此登录保存到密语？";
  bar.appendChild(label);

  const save = document.createElement("button");
  save.type = "button"; // 防止连带触发表单的第二次提交
  save.className = "save";
  save.textContent = isUpdate ? "更新" : "保存";
  save.style.cssText =
    "border:none;background:#7c6cff;color:#fff;border-radius:6px;padding:4px 10px;font-size:12px;cursor:pointer";
  save.onclick = (e) => {
    if (!e.isTrusted) return; // 页面脚本合成 click 不得触发入库
    e.preventDefault();
    void confirmSave();
  };
  bar.appendChild(save);

  const cancel = document.createElement("button");
  cancel.type = "button";
  cancel.className = "cancel";
  cancel.textContent = "忽略";
  cancel.style.cssText =
    "border:none;background:transparent;color:#9aa0b4;border-radius:6px;padding:4px 10px;font-size:12px;cursor:pointer";
  cancel.onclick = (e) => {
    if (!e.isTrusted) return;
    e.preventDefault();
    dismissSavePrompt();
  };
  bar.appendChild(cancel);

  document.body.appendChild(bar);
  savePromptEl = bar;
}

function clearSavePromptElOnly() {
  savePromptEl?.remove();
  savePromptEl = null;
}

/**
 * 用户可信点击「保存/更新」后把候选发给桌面端（桌面端按同站同用户名规则最终裁决并要求真人确认）。
 * 发送即清空临时候选：无论成败都不保留明文。
 */
export async function confirmSave(): Promise<boolean> {
  const cand = pendingSave;
  if (!cand) return false;
  const req: NmRequest = { cmd: "save", host: cand.host, username: cand.username, password: cand.password };
  pendingSave = null; // 先摘除引用再等响应，失败也不复用旧明文
  const resp: NmResponse | undefined = await chrome.runtime.sendMessage(req).catch(() => undefined);
  clearSavePromptElOnly();
  if (resp?.ok) {
    showToast("✅ 已保存到密语");
    return true;
  }
  showToast(`❌ ${resp?.error ?? "保存失败"}`);
  return false;
}

/** 用户可信点击「忽略」：丢弃候选且不再发任何消息 */
export function dismissSavePrompt() {
  clearSavePrompt();
}

function initContentScript() {
  // 聚焦候选下拉：监听 focusin（冒泡，覆盖 Tab/点击进入输入框）
  document.addEventListener("focusin", onFocusIn, true);
  document.addEventListener("focusout", onFocusOut, true);
  document.addEventListener("keydown", onKeyDown, true);

  // 页面加载完成后检测密码框
  const observer = new MutationObserver(() => {
    const pwField = findPasswordField();
    if (pwField && !fillBtn) {
      injectFillButton(pwField);
    }
  });
  observer.observe(document.body, { childList: true, subtree: true });

  // 初始检测
  const pwField = findPasswordField();
  if (pwField) injectFillButton(pwField);

  // 长连接保持 service worker 存活：页面打开期间原生消息 port 常驻，
  // 点 🔑 时直接填充，避免 MV3 空闲终止后冷启动导致的数百 ms 延迟。
  // Chrome 123+ 页面进 bfcache 时会关掉该端口并抛 "Unchecked runtime.lastError:
  // ... moved into back/forward cache"。持引用 + onDisconnect 消费该错误以静默，
  // pageshow(persisted) 恢复时重连。
  let keepalivePort: chrome.runtime.Port | null = null;
  const connectKeepalive = () => {
    keepalivePort = chrome.runtime.connect({ name: "keepalive" });
    keepalivePort.onDisconnect.addListener(() => {
      chrome.runtime.lastError; // 消费 bfcache 关闭端口置位的 lastError，避免 Unchecked 警告
      keepalivePort = null;
    });
  };
  connectKeepalive();
  window.addEventListener("pageshow", (e) => {
    if (e.persisted && !keepalivePort) connectKeepalive();
  });

  // 监听来自 popup/service_worker 的填充命令与连接恢复广播
  chrome.runtime.onMessage.addListener((msg: any, _sender, sendResponse) => {
    if (msg.cmd === "nm-reconnected") {
      // 桌面端连接恢复：不刷新页面，自动重试上一次搜索/填充（若有未完成的尝试；
      // retry 语义：库仍锁定时只重现状态条，绝不自动弹解锁）
      if (statusChip) clearStatusChip();
      lastFillAttempt?.();
      sendResponse({ ok: true });
      return true;
    }
    if (msg.cmd === "fill" && msg.data && msg.host) {
      // 最后一道防线：弹窗发送的 host 与当前页域名不一致则拒绝填充
      const pageDomain = normalizeHost(window.location.href).hostname;
      if (pageDomain !== msg.host) {
        showToast("⚠️ 目标站点不匹配，已拒绝填充");
        sendResponse({ ok: false, error: "hostname_mismatch" });
        return true;
      }
      const pwField = findPasswordField();
      if (pwField) {
        fillFields(msg.data, pwField);
      }
      sendResponse({ ok: true });
      return true;
    }
    return true;
  });

  // 提交捕获（capture 相位早于站点处理器，导航前抢到明文）；合成 submit 一律忽略
  document.addEventListener(
    "submit",
    (e) => {
      if (!e.isTrusted) return;
      const form = e.target as HTMLFormElement | null;
      if (form) void offerSave(form);
    },
    true,
  );

  // 导航 / bfcache 进出前丢掉待保存候选与聚焦下拉：明文不跨页面存活
  window.addEventListener("pagehide", () => {
    clearSavePrompt();
    clearFocusDropdown();
  });
}

// 测试环境跨文件复用进程时可能落到无 DOM 的上下文；生产扩展恒有 document+chrome
if (typeof document !== "undefined" && typeof chrome !== "undefined") {
  initContentScript();
}
