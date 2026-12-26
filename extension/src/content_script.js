"use strict";
(() => {
  // extension/src/domain.js
  var SLD_SECOND = /* @__PURE__ */ new Set(["com", "net", "org", "co"]);
  function parseUrl(raw) {
    const withScheme = raw.includes("://") ? raw : `https://${raw}`;
    try {
      return new URL(withScheme);
    } catch {
      return null;
    }
  }
  function normalizeHost(url) {
    const u = parseUrl(url);
    if (!u)
      return { host: "", hostname: "" };
    const hostname = u.hostname.toLowerCase().replace(/^www\./, "");
    const host = u.host.toLowerCase().replace(/^www\./, "");
    return { host, hostname };
  }
  function registrableDomain(host) {
    const parts = host.toLowerCase().split(".");
    if (parts.length >= 3 && SLD_SECOND.has(parts[parts.length - 2])) {
      return parts.slice(-3).join(".");
    }
    if (parts.length >= 2)
      return parts.slice(-2).join(".");
    return host.toLowerCase();
  }
  function matchTier(entryUrl, pageUrl) {
    const e = parseUrl(entryUrl);
    const p = parseUrl(pageUrl);
    if (!e || !p)
      return 0;
    const eN = normalizeHost(entryUrl);
    const pN = normalizeHost(pageUrl);
    if (!eN.host || !pN.host)
      return 0;
    if (eN.host === pN.host) {
      if (e.pathname === p.pathname) {
        return e.protocol === p.protocol ? 1 : 2;
      }
      return 3;
    }
    if (eN.hostname && pN.hostname && registrableDomain(eN.hostname) === registrableDomain(pN.hostname) && e.port === p.port) {
      return 4;
    }
    return 0;
  }

  // extension/src/match-policy.js
  function classifyMatch(entryUrl, pageUrl) {
    const tier = matchTier(entryUrl, pageUrl);
    if (tier >= 1 && tier <= 3)
      return "exact";
    if (tier === 4)
      return "registrable";
    return "reject";
  }
  function toSafe(e, level) {
    return {
      id: e.id,
      title: e.title,
      username: e.username,
      url: e.url,
      category: e.category,
      favorite: e.favorite ?? false,
      lastUsedAt: e.last_used_at ?? 0,
      match: level
    };
  }
  function isDomainRoot(entryUrl) {
    const hostname = normalizeHost(entryUrl).hostname;
    return hostname !== "" && registrableDomain(hostname) === hostname;
  }
  function rankCandidates(candidates) {
    const levelRank = (m) => m === "exact" ? 0 : 1;
    return candidates.map((c, i) => ({ c, i })).sort((a, b) => {
      const lv = levelRank(a.c.match) - levelRank(b.c.match);
      if (lv !== 0)
        return lv;
      if (a.c.favorite !== b.c.favorite)
        return a.c.favorite ? -1 : 1;
      const ar = isDomainRoot(a.c.url);
      const br = isDomainRoot(b.c.url);
      if (ar !== br)
        return ar ? -1 : 1;
      if (a.c.lastUsedAt !== b.c.lastUsedAt)
        return b.c.lastUsedAt - a.c.lastUsedAt;
      return a.i - b.i;
    }).map((x) => x.c);
  }
  function dedupeById(groups) {
    const seen = /* @__PURE__ */ new Set();
    const out = [];
    for (const g of groups) {
      for (const e of g) {
        if (seen.has(e.id))
          continue;
        seen.add(e.id);
        out.push(e);
      }
    }
    return out;
  }
  function chooseFill(entries, pageUrl) {
    if (!pageUrl || normalizeHost(pageUrl).hostname === "")
      return { kind: "reject" };
    const candidates = rankCandidates(entries.map((e) => ({ e, level: classifyMatch(e.url, pageUrl) })).filter((x) => x.level !== "reject").map((x) => toSafe(x.e, x.level)));
    if (candidates.length === 0)
      return { kind: "reject" };
    return { kind: "fill", best: candidates[0], candidates };
  }
  function planSaveAction(entries, pageUrl, username) {
    const key = normalizeHost(pageUrl).hostname;
    if (!key)
      return { kind: "new" };
    const hit = entries.find((e) => normalizeHost(e.url).hostname === key && e.username === username);
    return hit ? { kind: "update", entry: hit } : { kind: "new" };
  }

  // extension/src/types.js
  function classifyStatus(resp) {
    if (resp?.ok)
      return "unlocked";
    const err = resp?.error ?? "";
    if (err.includes("\u5DF2\u9501\u5B9A"))
      return "locked";
    return "disconnected";
  }
  var CONN_COPY = {
    unlocked: { label: "\u5DF2\u8FDE\u63A5 \xB7 \u5DF2\u89E3\u9501", action: null, hint: null },
    locked: { label: "\u4FDD\u9669\u5E93\u5DF2\u9501\u5B9A", action: "\u89E3\u9501\u5E76\u7EE7\u7EED", hint: null },
    disconnected: { label: "\u672A\u8FDE\u63A5\u5BC6\u8BED", action: null, hint: "\u8BF7\u542F\u52A8 Cipher \u684C\u9762\u5E94\u7528" }
  };

  // extension/src/content_script.ts
  var TOAST_SWITCH_MS = 8e3;
  function findPasswordField() {
    return document.querySelector('input[type="password"]');
  }
  function findUsernameField(pwField) {
    const scopes = [pwField.closest("form"), document];
    const selector = 'input[type="text"], input[type="email"], input[type="tel"], input[name="username"], input[name="email"], input[name="login"], input[name="txt_username"]';
    for (const scope of scopes) {
      if (!scope) continue;
      const inputs = scope.querySelectorAll(selector);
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
  var fillBtn = null;
  function injectFillButton(pwField) {
    if (fillBtn) return;
    fillBtn = document.createElement("button");
    fillBtn.textContent = "\u{1F511}";
    fillBtn.title = "\u4F7F\u7528 Cipher \u586B\u5145\u5BC6\u7801";
    fillBtn.style.cssText = `
    position: absolute; right: 4px; top: 50%; transform: translateY(-50%);
    border: none; background: transparent; cursor: pointer;
    font-size: 18px; z-index: 9999; padding: 2px; line-height: 1;
  `;
    fillBtn.type = "button";
    fillBtn.onclick = (e) => {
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
  function showToastCss() {
    return "position:fixed;bottom:24px;left:50%;transform:translateX(-50%);background:#0e0f1a;color:#eceef7;padding:10px 16px;border-radius:10px;border:1px solid #7c6cff;font-size:13px;z-index:99999;box-shadow:0 4px 20px rgba(0,0,0,.4);white-space:nowrap";
  }
  function showToast(msg) {
    let el = document.getElementById("cipher-toast");
    if (!el) {
      el = document.createElement("div");
      el.id = "cipher-toast";
      el.style.cssText = showToastCss();
      document.body.appendChild(el);
    }
    el.textContent = msg;
    el.style.display = "block";
    clearTimeout(el._t);
    el._t = setTimeout(() => el.style.display = "none", 2500);
  }
  var statusChip = null;
  function clearStatusChip() {
    statusChip?.remove();
    statusChip = null;
  }
  function showStatusChip(state, onUnlockContinue) {
    clearStatusChip();
    const chip = document.createElement("div");
    chip.id = "cipher-status-chip";
    chip.style.cssText = "position:fixed;bottom:60px;left:50%;transform:translateX(-50%);background:#0e0f1a;color:#eceef7;padding:10px 14px;border-radius:10px;border:1px solid #7c6cff;font-size:13px;z-index:99999;box-shadow:0 4px 20px rgba(0,0,0,.4);display:flex;align-items:center;gap:10px";
    const copy = CONN_COPY[state];
    const label = document.createElement("span");
    label.textContent = state === "locked" ? `\u{1F512} ${copy.label}` : `\u{1F4F4} ${copy.label} \xB7 ${copy.hint}`;
    chip.appendChild(label);
    if (state === "locked" && onUnlockContinue) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.textContent = copy.action ?? "\u89E3\u9501\u5E76\u7EE7\u7EED";
      btn.style.cssText = "border:none;background:#7c6cff;color:#fff;border-radius:6px;padding:4px 10px;font-size:12px;cursor:pointer";
      btn.onclick = (e) => {
        if (!e.isTrusted) return;
        e.preventDefault();
        onUnlockContinue();
      };
      chip.appendChild(btn);
    }
    document.body.appendChild(chip);
    statusChip = chip;
  }
  var chooserPanel = null;
  function clearChooserPanel() {
    chooserPanel?.remove();
    chooserPanel = null;
  }
  function renderInPageChooser(candidates, pwField) {
    clearChooserPanel();
    const panel = document.createElement("div");
    panel.id = "cipher-chooser";
    panel.style.cssText = "position:fixed;bottom:60px;left:50%;transform:translateX(-50%);background:#0e0f1a;color:#eceef7;padding:12px 14px;border-radius:12px;border:1px solid #7c6cff;font-size:13px;z-index:99999;box-shadow:0 4px 20px rgba(0,0,0,.4);min-width:260px;max-width:340px";
    const title = document.createElement("div");
    title.textContent = "\u9009\u62E9\u8981\u586B\u5145\u7684\u6761\u76EE";
    title.style.cssText = "font-weight:600;margin-bottom:8px;color:#fff";
    panel.appendChild(title);
    for (const c of candidates) {
      const row = document.createElement("div");
      row.style.cssText = "display:flex;align-items:center;gap:8px;padding:6px 0;border-bottom:1px solid #26273a";
      const info = document.createElement("div");
      info.style.cssText = "flex:1;min-width:0";
      const t = document.createElement("div");
      t.textContent = (c.favorite ? "\u2605 " : "") + c.title;
      t.style.cssText = "font-weight:500;color:#fff;overflow:hidden;text-overflow:ellipsis;white-space:nowrap";
      const s = document.createElement("div");
      s.textContent = c.match === "registrable" ? `${c.username} \xB7 \u7236\u57DF\u5339\u914D` : c.username;
      s.style.cssText = "font-size:11px;color:#9aa0b4";
      info.appendChild(t);
      info.appendChild(s);
      row.appendChild(info);
      const pick = document.createElement("button");
      pick.type = "button";
      pick.className = "pick";
      pick.textContent = "\u9009\u62E9";
      pick.style.cssText = "border:none;background:#7c6cff;color:#fff;border-radius:6px;padding:4px 10px;font-size:12px;cursor:pointer";
      pick.onclick = (e) => {
        if (!e.isTrusted) return;
        e.preventDefault();
        void pickCandidate(c, pwField);
      };
      row.appendChild(pick);
      panel.appendChild(row);
    }
    const cancel = document.createElement("button");
    cancel.type = "button";
    cancel.textContent = "\u53D6\u6D88";
    cancel.style.cssText = "margin-top:8px;border:none;background:transparent;color:#9aa0b4;border-radius:6px;padding:4px 10px;font-size:12px;cursor:pointer";
    cancel.onclick = (e) => {
      if (!e.isTrusted) return;
      clearChooserPanel();
    };
    panel.appendChild(cancel);
    document.body.appendChild(panel);
    chooserPanel = panel;
  }
  async function pickCandidate(c, pwField, pageUrl = window.location.href) {
    if (classifyMatch(c.url, pageUrl) === "reject") {
      clearChooserPanel();
      showToast("\u26A0\uFE0F \u76EE\u6807\u7AD9\u70B9\u4E0D\u5339\u914D\uFF0C\u5DF2\u62D2\u7EDD\u586B\u5145");
      return;
    }
    const resp = await chrome.runtime.sendMessage({ cmd: "get", id: c.id }).catch(() => void 0);
    if (!resp?.ok || !resp.data) {
      clearChooserPanel();
      showToast(`\u274C ${resp?.error ?? "\u83B7\u53D6\u6761\u76EE\u5931\u8D25"}`);
      return;
    }
    clearChooserPanel();
    fillFields(resp.data, pwField);
  }
  function fillFields(full, pwField) {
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
  async function fillEntry(entry, pwField) {
    const resp = await chrome.runtime.sendMessage({ cmd: "get", id: entry.id }).catch(() => void 0);
    if (!resp?.ok || !resp.data) return resp?.error ?? "\u83B7\u53D6\u6761\u76EE\u5931\u8D25";
    const full = resp.data;
    fillFields({ username: full.username, password: full.password }, pwField);
    full.password = "";
    resp.data = null;
    return null;
  }
  async function fillWithSwitch(decision, pwField) {
    const err = await fillEntry(decision.best, pwField);
    if (err) {
      showToast(`\u274C ${err}`);
      return;
    }
    showSwitchToast(decision, pwField);
  }
  function showSwitchToast(decision, pwField) {
    let el = document.getElementById("cipher-toast");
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
    label.textContent = `\u2705 \u5DF2\u586B\u5145 ${decision.best.title}`;
    el.appendChild(label);
    const sw = document.createElement("button");
    sw.type = "button";
    sw.textContent = "\u5207\u6362\u8D26\u53F7";
    sw.style.cssText = "border:none;background:#7c6cff;color:#fff;border-radius:6px;padding:3px 8px;font-size:12px;cursor:pointer";
    sw.onclick = (e) => {
      if (!e.isTrusted) return;
      e.preventDefault();
      renderInPageChooser(decision.candidates, pwField);
      el.style.display = "none";
    };
    el.appendChild(sw);
    clearTimeout(el._t);
    el._t = setTimeout(() => el.style.display = "none", TOAST_SWITCH_MS);
  }
  var lastFillAttempt = null;
  async function handleFill(pwField, pageUrlArg) {
    const pageUrl = pageUrlArg ?? window.location.href;
    const pageHost = normalizeHost(pageUrl).hostname;
    if (!pageHost) return;
    await runFillAttempt(pwField, pageUrl, pageHost, "gesture");
  }
  async function runFillAttempt(pwField, pageUrl, pageHost, source) {
    lastFillAttempt = () => void runFillAttempt(pwField, pageUrl, pageHost, "retry");
    const resp = await chrome.runtime.sendMessage({ cmd: "search", query: pageHost }).catch(() => void 0);
    const conn = classifyStatus(resp);
    if (conn === "locked") {
      if (source === "gesture") {
        await unlockAndContinue(pwField, pageUrl);
      } else {
        showStatusChip("locked", () => void unlockAndContinue(pwField, pageUrl));
      }
      return;
    }
    if (conn === "disconnected") {
      showStatusChip("disconnected", null);
      return;
    }
    clearStatusChip();
    const candidates = resp.data ?? [];
    const decision = chooseFill(candidates, pageUrl);
    if (decision.kind === "fill" && decision.best.match === "exact") {
      return fillWithSwitch(decision, pwField);
    }
    const pageReg = registrableDomain(pageHost);
    const resp2 = await chrome.runtime.sendMessage({ cmd: "search", query: pageReg }).catch(() => void 0);
    if (resp2 && !resp2.ok) {
      if (decision.kind === "fill") return fillWithSwitch(decision, pwField);
      showToast(`\u274C ${resp2.error ?? "\u641C\u7D22\u5931\u8D25"}`);
      return;
    }
    const decision2 = chooseFill(dedupeById([candidates, resp2?.data ?? []]), pageUrl);
    if (decision2.kind === "fill") return fillWithSwitch(decision2, pwField);
    showToast("\u672A\u627E\u5230\u5339\u914D\u7684\u6761\u76EE");
  }
  async function unlockAndContinue(pwField, pageUrlArg) {
    const pageUrl = pageUrlArg ?? window.location.href;
    const pageHost = normalizeHost(pageUrl).hostname;
    if (!pageHost) return;
    const u = await chrome.runtime.sendMessage({ cmd: "unlock" }).catch(() => void 0);
    if (!u?.ok) {
      showStatusChip("locked", () => void unlockAndContinue(pwField, pageUrl));
      showToast(`\u274C ${u?.error ?? "\u89E3\u9501\u5931\u8D25"}`);
      return;
    }
    clearStatusChip();
    await runFillAttempt(pwField, pageUrl, pageHost, "gesture");
  }
  var focusDropdown = null;
  var focusDebounce = null;
  var focusField = null;
  function clearFocusDropdown() {
    focusDropdown?.remove();
    focusDropdown = null;
  }
  function collectCandidates(entries, pageUrl) {
    if (!entries?.length) return [];
    const out = [];
    for (const e of entries) {
      const match = classifyMatch(e.url, pageUrl);
      if (match !== "reject") {
        out.push({ id: e.id, title: e.title, username: e.username, url: e.url, category: e.category, favorite: e.favorite ?? false, lastUsedAt: e.last_used_at ?? 0, match });
      }
    }
    return out;
  }
  function isFillTarget(el) {
    if (!(el instanceof HTMLInputElement)) return false;
    if (el.type === "password") return true;
    if (!/user|login|account|email|mail|mobile|phone|用户名|账号|邮箱|手机/i.test(`${el.name} ${el.id} ${el.placeholder}`)) {
      return false;
    }
    return !!el.closest("form")?.querySelector('input[type="password"]') || !!document.querySelector('input[type="password"]');
  }
  function renderFocusDropdown(field, candidates, state) {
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
      label.textContent = "\u{1F512} \u4FDD\u9669\u5E93\u5DF2\u9501\u5B9A";
      const btn = document.createElement("button");
      btn.type = "button";
      btn.textContent = "\u89E3\u9501\u5E76\u7EE7\u7EED";
      btn.style.cssText = "border:none;background:#7c6cff;color:#fff;border-radius:6px;padding:4px 10px;font-size:12px;cursor:pointer";
      btn.onclick = (e) => {
        if (!e.isTrusted) return;
        e.preventDefault();
        void (async () => {
          const u = await chrome.runtime.sendMessage({ cmd: "unlock" }).catch(() => void 0);
          if (!u?.ok) {
            clearFocusDropdown();
            showToast(`\u274C ${u?.error ?? "\u89E3\u9501\u5931\u8D25"}`);
            return;
          }
          await openFocusDropdown(field);
        })();
      };
      row.append(label, btn);
      panel.appendChild(row);
    } else {
      for (const c of candidates) {
        const row = document.createElement("div");
        row.style.cssText = "display:flex;align-items:center;gap:8px;padding:8px 10px;cursor:pointer;border-radius:6px";
        row.onmouseenter = () => row.style.background = "rgba(124,108,255,.14)";
        row.onmouseleave = () => row.style.background = "transparent";
        const info = document.createElement("div");
        info.style.cssText = "flex:1;min-width:0";
        const t = document.createElement("div");
        t.textContent = c.title;
        t.style.cssText = "font-weight:500;color:#fff;overflow:hidden;text-overflow:ellipsis;white-space:nowrap";
        const s = document.createElement("div");
        s.textContent = c.match === "registrable" ? `${c.username || "\u65E0\u7528\u6237\u540D"} \xB7 \u7236\u57DF\u5339\u914D` : c.username || "\u65E0\u7528\u6237\u540D";
        s.style.cssText = "font-size:11px;color:#9aa0b4;overflow:hidden;text-overflow:ellipsis;white-space:nowrap";
        info.append(t, s);
        row.appendChild(info);
        row.addEventListener("mousedown", (e) => {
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
  async function openFocusDropdown(field, pageUrlArg) {
    if (focusField !== null && focusField !== field) return;
    focusField = field;
    const pageUrl = pageUrlArg ?? window.location.href;
    const pageHost = normalizeHost(pageUrl).hostname;
    if (!pageHost) return;
    const resp = await chrome.runtime.sendMessage({ cmd: "search", query: pageHost }).catch(() => void 0);
    const conn = classifyStatus(resp);
    if (conn === "disconnected") return;
    if (conn === "locked") {
      renderFocusDropdown(field, [], "locked");
      return;
    }
    let merged = resp?.data ?? [];
    const pageReg = registrableDomain(pageHost);
    if (pageReg && pageReg !== pageHost) {
      const resp2 = await chrome.runtime.sendMessage({ cmd: "search", query: pageReg }).catch(() => void 0);
      if (resp2?.ok) {
        const more = resp2.data ?? [];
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
  function onFocusIn(e) {
    const target = e.target;
    if (!isFillTarget(target)) return;
    const field = target;
    focusField = field;
    if (focusDebounce) clearTimeout(focusDebounce);
    focusDebounce = setTimeout(() => void openFocusDropdown(field), 150);
  }
  function onFocusOut() {
    setTimeout(() => {
      if (focusDropdown?.contains(document.activeElement)) return;
      clearFocusDropdown();
    }, 0);
  }
  function onKeyDown(e) {
    if (e.key === "Escape") clearFocusDropdown();
  }
  var pendingSave = null;
  var savePromptEl = null;
  function clearSavePrompt() {
    savePromptEl?.remove();
    savePromptEl = null;
    pendingSave = null;
  }
  function findNewPasswordField(pwInputs) {
    const filled = pwInputs.filter((i) => i.value);
    if (filled.length === 0) return null;
    const byAttr = filled.find((i) => i.getAttribute("autocomplete") === "new-password");
    if (byAttr) return byAttr;
    const hint = /new|repeat|confirm|再次|确认|新密码/i;
    const byHint = filled.find((i) => hint.test(`${i.name} ${i.id} ${i.placeholder}`));
    if (byHint) return byHint;
    return filled[filled.length - 1];
  }
  async function offerSave(scope, originArg) {
    const pageUrl = originArg ?? window.location.href;
    let origin = "";
    try {
      origin = new URL(pageUrl).origin;
    } catch {
      return;
    }
    if (!origin || origin === "null") return;
    const pwInputs = Array.from(scope.querySelectorAll('input[type="password"]'));
    if (pwInputs.length === 0) return;
    const pwField = findNewPasswordField(pwInputs);
    const password = pwField?.value ?? "";
    if (!password) {
      clearSavePrompt();
      return;
    }
    const username = findUsernameField(pwInputs[0])?.value?.trim() ?? "";
    const resp = await chrome.runtime.sendMessage({ cmd: "search", query: normalizeHost(origin).hostname }).catch(() => void 0);
    if (!resp?.ok) return;
    const candidates = resp.data ?? [];
    const plan = planSaveAction(candidates, origin, username);
    pendingSave = { host: origin, username, password };
    renderSavePrompt(plan.kind === "update");
  }
  function renderSavePrompt(isUpdate) {
    clearSavePromptElOnly();
    const bar = document.createElement("div");
    bar.id = "cipher-save-prompt";
    bar.style.cssText = "position:fixed;bottom:60px;left:50%;transform:translateX(-50%);background:#0e0f1a;color:#eceef7;padding:10px 14px;border-radius:10px;border:1px solid #7c6cff;font-size:13px;z-index:99999;box-shadow:0 4px 20px rgba(0,0,0,.4);display:flex;align-items:center;gap:10px";
    const label = document.createElement("span");
    label.textContent = isUpdate ? "\u{1F511} \u8BE5\u7AD9\u70B9\u5DF2\u6709\u6761\u76EE\uFF0C\u66F4\u65B0\u5BC6\u7801\uFF1F" : "\u{1F511} \u5C06\u6B64\u767B\u5F55\u4FDD\u5B58\u5230\u5BC6\u8BED\uFF1F";
    bar.appendChild(label);
    const save = document.createElement("button");
    save.type = "button";
    save.className = "save";
    save.textContent = isUpdate ? "\u66F4\u65B0" : "\u4FDD\u5B58";
    save.style.cssText = "border:none;background:#7c6cff;color:#fff;border-radius:6px;padding:4px 10px;font-size:12px;cursor:pointer";
    save.onclick = (e) => {
      if (!e.isTrusted) return;
      e.preventDefault();
      void confirmSave();
    };
    bar.appendChild(save);
    const cancel = document.createElement("button");
    cancel.type = "button";
    cancel.className = "cancel";
    cancel.textContent = "\u5FFD\u7565";
    cancel.style.cssText = "border:none;background:transparent;color:#9aa0b4;border-radius:6px;padding:4px 10px;font-size:12px;cursor:pointer";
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
  async function confirmSave() {
    const cand = pendingSave;
    if (!cand) return false;
    const req = { cmd: "save", host: cand.host, username: cand.username, password: cand.password };
    pendingSave = null;
    const resp = await chrome.runtime.sendMessage(req).catch(() => void 0);
    clearSavePromptElOnly();
    if (resp?.ok) {
      showToast("\u2705 \u5DF2\u4FDD\u5B58\u5230\u5BC6\u8BED");
      return true;
    }
    showToast(`\u274C ${resp?.error ?? "\u4FDD\u5B58\u5931\u8D25"}`);
    return false;
  }
  function dismissSavePrompt() {
    clearSavePrompt();
  }
  function initContentScript() {
    document.addEventListener("focusin", onFocusIn, true);
    document.addEventListener("focusout", onFocusOut, true);
    document.addEventListener("keydown", onKeyDown, true);
    const observer = new MutationObserver(() => {
      const pwField2 = findPasswordField();
      if (pwField2 && !fillBtn) {
        injectFillButton(pwField2);
      }
    });
    observer.observe(document.body, { childList: true, subtree: true });
    const pwField = findPasswordField();
    if (pwField) injectFillButton(pwField);
    let keepalivePort = null;
    const connectKeepalive = () => {
      keepalivePort = chrome.runtime.connect({ name: "keepalive" });
      keepalivePort.onDisconnect.addListener(() => {
        chrome.runtime.lastError;
        keepalivePort = null;
      });
    };
    connectKeepalive();
    window.addEventListener("pageshow", (e) => {
      if (e.persisted && !keepalivePort) connectKeepalive();
    });
    chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
      if (msg.cmd === "nm-reconnected") {
        if (statusChip) clearStatusChip();
        lastFillAttempt?.();
        sendResponse({ ok: true });
        return true;
      }
      if (msg.cmd === "fill" && msg.data && msg.host) {
        const pageDomain = normalizeHost(window.location.href).hostname;
        if (pageDomain !== msg.host) {
          showToast("\u26A0\uFE0F \u76EE\u6807\u7AD9\u70B9\u4E0D\u5339\u914D\uFF0C\u5DF2\u62D2\u7EDD\u586B\u5145");
          sendResponse({ ok: false, error: "hostname_mismatch" });
          return true;
        }
        const pwField2 = findPasswordField();
        if (pwField2) {
          fillFields(msg.data, pwField2);
        }
        sendResponse({ ok: true });
        return true;
      }
      return true;
    });
    document.addEventListener(
      "submit",
      (e) => {
        if (!e.isTrusted) return;
        const form = e.target;
        if (form) void offerSave(form);
      },
      true
    );
    window.addEventListener("pagehide", () => {
      clearSavePrompt();
      clearFocusDropdown();
    });
  }
  if (typeof document !== "undefined" && typeof chrome !== "undefined") {
    initContentScript();
  }
})();
