<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { prefersReducedMotion } from "svelte/motion";
  import { fade } from "svelte/transition";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { api } from "$lib/api";
  import Icon from "$lib/components/common/Icon.svelte";
  import ConfirmModal from "$lib/components/common/ConfirmModal.svelte";
  import { GateActions, gateErrorMessage, runProtectedAction } from "$lib/components/common/sensitive-action";
  import { writeClipboard } from "$lib/clipboard";
  import { isLogin, typeLabel } from "$lib/entry-fields";
  import type { Entry, SafeEntry, PasskeyRecord, PasswordRecord, PhishFinding } from "$lib/types";

  let { entry, phish, onPhishOpen, onPhishCopy, onclose, onEdit, onCopy, onUpdated, clearSeconds = 30 }: {
    entry: SafeEntry;
    phish?: PhishFinding;
    onPhishOpen?: (f: PhishFinding) => void;
    onPhishCopy?: (f: PhishFinding) => void;
    onclose: () => void;
    onEdit: () => void;
    onCopy: () => void;
    onUpdated?: (id: string) => void;
    clearSeconds?: number;
  } = $props();

  let history: PasswordRecord[] = $state(untrack(() => entry.password_history ?? []));
  let restoreTarget: PasswordRecord | null = $state(null);
  let restoreError = $state("");
  /** 门反馈:敏感操作取消/失败的可见提示(替代原静默吞错;8s 自动清除) */
  let gateError = $state("");
  let gateErrorTimer: ReturnType<typeof setTimeout> | undefined;
  function showGateError(e: unknown) {
    gateError = gateErrorMessage(e) || "操作未完成";
    clearTimeout(gateErrorTimer);
    gateErrorTimer = setTimeout(() => (gateError = ""), 8_000);
  }
  let code = $state("");
  let remaining = $state(30);
  let timer: ReturnType<typeof setInterval> | undefined;
  let pwRevealed = $state(false);
  let pwVerifying = $state(false);
  let pwRevealing = $state(false);
  let pwRevealedAt = 0;
  let historyRevealed: number | null = $state(null);
  /** 按需从后端拉取的明文密码（仅显示期间持有，隐藏即清空） */
  let revealedPassword = $state("");
  /** 是否尝试过加载 TOTP 验证码成功（SafeEntry 无 totp_secret，需探测） */
  let hasTotp = $state(false);
  /** 密码显示 10 秒后自动隐藏，缩短明文在前端内存中的驻留窗口 */
  let pwRevealTimer: ReturnType<typeof setTimeout> | undefined;
  function autoHidePwReveal() {
    if (pwRevealed) {
      pwRevealed = false;
      revealedPassword = "";
    }
  }

  /** C18：组合复制后按设置秒数清空剪贴板 */
  let comboClearTimer: ReturnType<typeof setTimeout> | undefined;

  /** V45：password 型自定义字段明文（SafeEntry 里是掩码），按 label 记录，仅显示期间持有 */
  let revealedFields = $state<Map<string, string>>(new Map());
  let fieldRevealTimer: ReturnType<typeof setTimeout> | undefined;
  function clearRevealedFields() {
    revealedFields = new Map();
  }
  function autoHideFieldReveal() {
    clearRevealedFields();
  }

  async function toggleFieldReveal(label: string) {
    if (revealedFields.has(label)) {
      const next = new Map(revealedFields);
      next.delete(label);
      revealedFields = next;
      return;
    }
    try {
      const value = await runProtectedAction(GateActions.revealCustomField, (t) =>
        api.revealCustomField(entry.id, label, t));
      revealedFields = new Map(revealedFields).set(label, value);
      gateError = "";
      clearTimeout(fieldRevealTimer);
      fieldRevealTimer = setTimeout(autoHideFieldReveal, 10_000);
    } catch (e) { showGateError(e); }
  }

  async function copyCustomField(label: string) {
    try {
      // Task 3：生物验证失败走主密码回退确认（仅重试一次）；后端命令已 touch+persist
      await runProtectedAction(GateActions.copyCustomField, (t) => api.copyCustomField(entry.id, label, t));
      gateError = "";
      api.notifyCopied("字段内容", 30);
    } catch (e) { showGateError(e); }
  }

  async function togglePwReveal() {
    if (pwRevealed) {
      pwRevealed = false;
      revealedPassword = "";  // 隐藏即清空明文，缩短密码在前端内存中的驻留窗口
      clearTimeout(pwRevealTimer);
      return;
    }
    if (pwVerifying || pwRevealing) return;
    pwRevealing = true;
    // P1：生物验证已下沉到后端 reveal_password（hello_confirm 开启时强制），
    // 前端不再预检，避免二次弹窗；验证失败后端返回 Err，此处经 showGateError 可见呈现
    try {
      const pw = await runProtectedAction(GateActions.revealPassword, (t) => api.revealPassword(entry.id, t));
      revealedPassword = pw;
      gateError = "";
      pwRevealed = true;
      pwRevealedAt = Date.now();
      clearTimeout(pwRevealTimer);
      pwRevealTimer = setTimeout(autoHidePwReveal, 10_000);
    } catch (e) { showGateError(e); }
    pwRevealing = false;
  }

  onMount(() => {
    void refreshCode();
    void api.entryHistory(entry.id).then((h) => (history = h)).catch(() => {});
    timer = setInterval(() => {
      const r = 30 - (Math.floor(Date.now() / 1000) % 30);
      remaining = r;
      if (r === 30) void refreshCode();
    }, 500);
    const onPrivacyHide = () => {
    if (!pwVerifying && !pwRevealing && Date.now() - pwRevealedAt > 500) {
      pwRevealed = false;
      revealedPassword = "";
    }
    clearRevealedFields();
  };
    window.addEventListener("privacy-hide", onPrivacyHide);
    return () => {
      clearInterval(timer);
      clearTimeout(pwRevealTimer);
      clearTimeout(fieldRevealTimer);
      clearTimeout(comboClearTimer);
      clearTimeout(gateErrorTimer);
      window.removeEventListener("privacy-hide", onPrivacyHide);
      // 组件销毁时清零明文，防内存残留
      revealedPassword = "";
      clearRevealedFields();
    };
  });

  async function refreshCode() {
    try {
      code = await api.getTotpCode(entry.id);
      hasTotp = true;
    } catch {
      code = "";
      hasTotp = false;
    }
  }

  function fmt(ts: number): string {
    if (!ts) return "—";
    const d = new Date(ts * 1000);
    const pad = (n: number) => String(n).padStart(2, "0");
    return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
  }

  async function copyUsername() {
    if (!entry.username) return;
    await api.copyUsername(entry.id);
    api.notifyCopied("用户名", 30);
  }

  async function copyUrl() {
    if (!entry.url) return;
    await writeClipboard(entry.url);
    api.notifyCopied("网址", 30);
  }

  /** 一键复制「用户名:密码」组合，方便粘贴登录 */
  async function copyCombo() {
    if (!entry.username) { await copyPassword(); return; }
    try {
      const pw = await runProtectedAction(GateActions.revealPassword, (t) => api.revealPassword(entry.id, t));
      const combo = `${entry.username}:${pw}`;
      await writeClipboard(combo);
      clearTimeout(comboClearTimer);
      if (clearSeconds > 0) {
        comboClearTimer = setTimeout(async () => { await writeClipboard(""); }, clearSeconds * 1000);
      }
      api.touchUsed(entry.id);
      api.notifyCopied("用户名与密码", clearSeconds);
      gateError = "";
    } catch (e) { showGateError(e); }
  }

  async function copyPassword() {
    try {
      // V43：先仿冒检测——命中疑似钓鱼域名则上抛确认，不直接复制
      const f = await api.phishCheck(entry.id).catch(() => null);
      if (f) { onPhishCopy?.(f); return; }
      // Task 3：生物验证失败走主密码回退确认（仅重试一次）
      await runProtectedAction(GateActions.copyPassword, (t) => api.copyPassword(entry.id, t));
      api.touchUsed(entry.id);
      gateError = "";
      api.notifyCopied("密码", clearSeconds);
    } catch (e) { showGateError(e); }
  }

  async function openExternal(e: Event) {
    e.preventDefault();
    if (!entry.url) return;
    if (phish && onPhishOpen) {
      onPhishOpen(phish);
      return;
    }
    await openUrl(entry.url);
  }

  /** entry 是脱敏 SafeEntry：直接展开回写会用掩码/缺省值覆盖真实数据
   *（TOTP 配置被清空、密码型自定义字段变掩码）。写路径先按 id 取完整 Entry 再改。 */
  async function updateFull(mutate: (full: Entry) => Entry) {
    const full = await runProtectedAction(GateActions.getEntry, (t) => api.getEntry(entry.id, t));
    await api.updateEntry(mutate(full));
  }

  async function confirmRestore() {
    if (!restoreTarget) return;
    restoreError = "";
    const target = restoreTarget;
    try {
      await updateFull((full) => ({ ...full, password: target.password }));
      // Task 3（审查 F-I1）：交互触发的历史刷新走回退确认；其失败/取消只影响列表展示，
      // 不得把已成功的恢复倒挂成「恢复失败」
      try {
        history = await runProtectedAction(GateActions.entryHistory, (t) => api.entryHistory(entry.id, t));
      } catch { /* 用户取消或刷新失败：保留旧历史展示 */ }
      restoreTarget = null;
      onUpdated?.(entry.id);
    } catch {
      restoreError = "恢复失败，请重试";
    }
  }

  // ── Passkey 台账 ──
  const isLoginEntry = $derived(!entry.entry_type || entry.entry_type === "login");
  const passkeys = $derived(entry.passkeys ?? []);
  let showAddPasskey = $state(false);
  let passkeyDelete: PasskeyRecord | null = $state(null);
  let pkCredentialId = $state("");
  let pkRpId = $state("");
  let pkRpName = $state("");
  let pkUserHandle = $state("");
  let pkPublicKey = $state("");
  let pkErr = $state("");

  async function addPasskey() {
    if (!pkCredentialId.trim() || !pkRpId.trim()) return;
    pkErr = "";
    const pk: PasskeyRecord = {
      credential_id: pkCredentialId.trim(),
      rp_id: pkRpId.trim(),
      rp_name: pkRpName.trim() || null,
      user_handle: pkUserHandle.trim(),
      public_key: pkPublicKey.trim(),
      created_at: Math.floor(Date.now() / 1000),
      last_used_at: 0,
    };
    try {
      await updateFull((full) => ({ ...full, passkeys: [...(full.passkeys ?? []), pk] }));
      showAddPasskey = false;
      pkCredentialId = pkRpId = pkRpName = pkUserHandle = pkPublicKey = "";
      onUpdated?.(entry.id);
    } catch (e) {
      pkErr = String(e);
    }
  }

  async function removePasskey() {
    if (!passkeyDelete) return;
    const target = passkeyDelete.credential_id;
    passkeyDelete = null;
    try {
      await updateFull((full) => ({ ...full, passkeys: (full.passkeys ?? []).filter((p) => p.credential_id !== target) }));
      onUpdated?.(entry.id);
    } catch (e) {
      pkErr = String(e);
    }
  }
</script>

<div class="modal-backdrop" out:fade={{ duration: prefersReducedMotion.current ? 0 : 150 }}>
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="modal detail-modal" onclick={(e) => e.stopPropagation()}>
    <div class="modal-head">
      <div class="modal-eyebrow" aria-hidden="true">ENTRY · 条目详情</div>
      <h2>{entry.title}</h2>
      <button class="btn-icon" title="关闭" onclick={onclose}><Icon name="x" size={15} /></button>
    </div>

    <div class="detail-scroll">
    <div class="detail-meta">
      {#if isLogin(entry)}
        {#if entry.username}
          <span class="meta-chip user-chip">
            <Icon name="user" size={12} /> {entry.username}
            <button class="btn-icon chip-copy" title="复制用户名" aria-label="复制用户名" onclick={() => void copyUsername()}>
              <Icon name="copy" size={11} />
            </button>
          </span>
        {/if}
      {/if}
      {#each entry.categories as c}<span class="meta-chip">{c}</span>{/each}
      {#if entry.favorite}<span class="meta-chip fav-chip"><Icon name="star-filled" size={11} /> 星标</span>{/if}
      {#if !isLogin(entry)}<span class="meta-chip">{typeLabel(entry.entry_type)}</span>{/if}
      <div class="detail-dates">
        <span class="detail-date"><span class="detail-muted">创建</span> <span class="detail-date-val">{fmt(entry.created_at)}</span></span>
        <span class="detail-date"><span class="detail-muted">更新</span> <span class="detail-date-val">{fmt(entry.updated_at)}</span></span>
        {#if entry.last_used_at > 0}
          <span class="detail-date"><span class="detail-muted">上次使用</span> <span class="detail-date-val">{fmt(entry.last_used_at)}</span></span>
        {/if}
      </div>
    </div>

    {#if isLogin(entry)}
      {#if entry.url}
        <div class="detail-url-row">
          <a class="detail-url" href={entry.url} onclick={openExternal}>
            <Icon name="tag" size={13} /> {entry.url}
          </a>
          <button class="btn-ghost btn-icon" title="复制网址" onclick={() => void copyUrl()}>
            <Icon name="copy" size={13} />
          </button>
        </div>
      {/if}
    {/if}

    {#if isLogin(entry)}
      <div class="detail-sec">
        <div class="detail-pw-card">
          <div class="detail-pw-head">
            <Icon name="lock" size={13} />
            <span>密码</span>
            <span class="detail-muted detail-pw-time">最后修改 {fmt(entry.password_changed_at)}</span>
          </div>
          <div class="detail-pw-body">
            <span class="mono">{pwRevealed ? revealedPassword : "•".repeat(8)}</span>
            <div class="detail-pw-actions">
              <button class="btn-ghost btn-icon" title={pwRevealed ? "隐藏密码" : "显示密码"} onclick={() => void togglePwReveal()}>
                <Icon name={pwRevealed ? "eye-off" : "eye"} size={14} />
              </button>
              <button class="btn-ghost btn-icon" title="复制密码" onclick={() => void copyPassword()}>
                <Icon name="copy" size={14} />
              </button>
              {#if entry.username}
                <button class="btn-ghost btn-icon" title="复制 用户名:密码" onclick={() => void copyCombo()}>
                  <Icon name="key" size={14} />
                </button>
              {/if}
            </div>
          </div>
          {#if gateError}<p class="detail-gate-error" role="alert">{gateError}</p>{/if}
        </div>
      </div>
    {/if}

    {#if isLogin(entry)}
      {#if hasTotp}
        <div class="detail-sec">
          <div class="detail-totp-card">
            <div class="detail-pw-head">
              <Icon name="clock" size={13} />
              <span>两步验证码（TOTP）</span>
            </div>
            <div class="totp-wrap">
              <svg class="totp-ring" width="48" height="48" viewBox="0 0 54 54">
                <circle cx="27" cy="27" r="23" fill="none" stroke="var(--border)" stroke-width="3" />
                <circle
                  cx="27"
                  cy="27"
                  r="23"
                  fill="none"
                  stroke="var(--accent-text)"
                  stroke-width="3"
                  stroke-linecap="round"
                  stroke-dasharray={`${(remaining / 30) * 144.5} 144.5`}
                  transform="rotate(-90 27 27)"
                />
              </svg>
              <span class="totp-code mono">{code || "······"}</span>
              <button class="btn-ghost btn-icon" title="复制验证码" onclick={() => {
              if (code) {
                api.copyTotp(entry.id);
                api.touchUsed(entry.id);
                api.notifyCopied("验证码", 30);
              }
            }}>
                <Icon name="copy" size={14} />
              </button>
            </div>
          </div>
        </div>
      {/if}
    {/if}

    {#if entry.notes}
      <div class="detail-sec">
        <h3><Icon name="pencil" size={13} /> 备注</h3>
        <pre class="detail-notes">{entry.notes}</pre>
      </div>
    {/if}

    {#if entry.custom_fields && entry.custom_fields.length > 0}
      <div class="detail-sec">
        <h3><Icon name="list" size={13} /> 自定义字段</h3>
        {#each entry.custom_fields as f}
          <div class="cf-detail-row">
            <span class="cf-detail-label">{f.label}</span>
            <span class="cf-detail-value mono">
              {#if f.field_type === "password"}
                {revealedFields.get(f.label) ?? "••••••"}
              {:else}
                {f.value || "—"}
              {/if}
            </span>
            {#if f.field_type === "password"}
              <button class="btn-ghost btn-icon" title={revealedFields.has(f.label) ? "隐藏字段内容" : "显示字段内容"} onclick={() => void toggleFieldReveal(f.label)}>
                <Icon name={revealedFields.has(f.label) ? "eye-off" : "eye"} size={12} />
              </button>
              <button class="btn-ghost btn-icon" title="复制字段内容" onclick={() => void copyCustomField(f.label)}>
                <Icon name="copy" size={12} />
              </button>
            {/if}
            {#if f.field_type === "url" && f.value}
              <button class="btn-ghost btn-icon" title="打开" onclick={() => openUrl(f.value)}>
                <Icon name="external-link" size={12} />
              </button>
            {/if}
          </div>
        {/each}
        {#if gateError}<p class="detail-gate-error" role="alert">{gateError}</p>{/if}
      </div>
    {/if}

    {#if history.length > 0}
      <div class="detail-sec">
        <h3><Icon name="rotate-ccw" size={13} /> 历史密码（{history.length}）</h3>
        <div class="history-list">
          {#each history as h, i (i)}
            <div class="history-item">
              <span class="mono">{historyRevealed === i ? h.password : "•".repeat(Math.min(Math.max(h.password.length, 4), 20))}</span>
              <span class="detail-muted">{fmt(h.changed_at)}</span>
              <div class="history-actions">
                <button class="btn-ghost btn-icon" title={historyRevealed === i ? "隐藏" : "显示"} onclick={() => (historyRevealed = historyRevealed === i ? null : i)}>
                  <Icon name={historyRevealed === i ? "eye-off" : "eye"} size={12} />
                </button>
                <button class="btn-ghost btn-icon" title="恢复此密码" onclick={() => (restoreTarget = h)}>
                  <Icon name="rotate-ccw" size={12} />
                </button>
              </div>
            </div>
          {/each}
        </div>
      </div>
    {/if}

    {#if isLoginEntry}
      <div class="detail-sec">
        <h3 class="pk-sec-title">
          <Icon name="key" size={13} /> 密钥（Passkey）
          <button class="btn-ghost btn-icon pk-add-toggle" title="添加密钥" onclick={() => (showAddPasskey = !showAddPasskey)}>
            <Icon name="plus" size={13} />
          </button>
        </h3>
        {#if passkeys.length > 0}
          {#each passkeys as pk (pk.credential_id)}
            <div class="pk-row">
              <div class="pk-main">
                <span class="pk-rp">{pk.rp_name || pk.rp_id}</span>
                <span class="pk-detail">{pk.credential_id.slice(0, 8)}… · {new Date(pk.created_at * 1000).toLocaleDateString("zh-CN")}</span>
              </div>
              <button class="btn-ghost btn-icon" title="复制凭据 ID" onclick={() => void writeClipboard(pk.credential_id)}>
                <Icon name="copy" size={12} />
              </button>
              <button class="btn-ghost btn-icon" title="删除密钥" onclick={() => (passkeyDelete = pk)}>
                <Icon name="trash" size={12} />
              </button>
            </div>
          {/each}
        {:else}
          <p class="pk-empty">本设备此站点暂无 Passkey 台账记录。私钥保存在系统认证器（如钥匙串）内，此处仅记录公钥元数据。</p>
        {/if}

        {#if showAddPasskey}
          <div class="pk-add">
            <label>凭据 ID（base64url）<input class="pk-input" bind:value={pkCredentialId} placeholder="从 WebAuthn 调试输出获取" /></label>
            <label>RP 域名<input class="pk-input" bind:value={pkRpId} placeholder="如 example.com" /></label>
            <label>站点名称（可选）<input class="pk-input" bind:value={pkRpName} placeholder="如 示例站" /></label>
            <label>用户句柄（base64url）<input class="pk-input" bind:value={pkUserHandle} placeholder="可选" /></label>
            <label>公钥（base64url COSE）<input class="pk-input" bind:value={pkPublicKey} placeholder="可选" /></label>
            <div class="pk-add-actions">
              <button class="btn-primary" disabled={!pkCredentialId.trim() || !pkRpId.trim()} onclick={() => void addPasskey()}>保存密钥</button>
              <button class="btn-ghost" onclick={() => (showAddPasskey = false)}>取消</button>
            </div>
          </div>
        {/if}

        {#if pkErr}
          <div class="pk-err">{pkErr}</div>
        {/if}
      </div>
    {/if}

    {#if passkeyDelete}
      <ConfirmModal
        title="删除 Passkey 台账"
        message="仅移除本应用的公钥记录，不影响系统认证器（钥匙串/安全隔区）内的私钥，该站点仍可用 Passkey 登录。确定删除？"
        confirmText="删除"
        onConfirm={() => void removePasskey()}
        onCancel={() => (passkeyDelete = null)}
      />
    {/if}

    </div>

    <div class="detail-foot">
      <button class="btn-primary" onclick={onEdit}><Icon name="pencil" size={14} /> 编辑</button>
      <button class="btn-secondary" onclick={onclose}>关闭</button>
    </div>

    {#if restoreTarget}
      <ConfirmModal
        title="恢复旧密码"
        message="确定把当前密码替换为该历史密码？当前密码会记入历史。{restoreError ? `（${restoreError}）` : ''}"
        confirmText="恢复"
        onConfirm={() => void confirmRestore()}
        onCancel={() => (restoreTarget = null)}
      />
    {/if}
  </div>
</div>

<style>
  .detail-modal {
    width: min(480px, 92%);
    max-height: 86%;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  .detail-scroll {
    overflow-y: auto;
    min-height: 0;
    padding: 2px 2px 8px 0;
    flex: 1;
  }
  .user-chip,
  .fav-chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .detail-dates {
    width: 100%;
    display: flex;
    flex-wrap: wrap;
    gap: 4px 12px;
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }
  .detail-meta {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 10px;
    margin-bottom: 8px;
  }
  .detail-muted {
    font-size: 12px;
    color: var(--text-muted);
  }
  .detail-url-row {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 6px 0 2px;
  }
  .detail-url {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 13px;
    color: var(--accent-text);
    text-decoration: none;
    word-break: break-all;
    flex: 1;
    min-width: 0;
  }
  .chip-copy {
    padding: 1px;
    margin-left: 3px;
    color: inherit;
  }
  .chip-copy:hover {
    background: color-mix(in srgb, var(--accent) 25%, transparent);
    color: #fff;
  }
  .detail-sec {
    margin-top: 14px;
  }
  .detail-sec h3 {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0 0 8px;
    font-size: 12px;
    font-weight: 400;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--text-muted);
  }

  /* 密码卡片 */
  .detail-pw-card {
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    overflow: hidden;
  }
  .detail-pw-head {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 8px 12px;
    font-size: 12px;
    color: var(--text-muted);
    background: var(--surface-solid);
    border-bottom: 1px solid var(--border);
    border-radius: calc(var(--radius-md) - 1px) calc(var(--radius-md) - 1px) 0 0;
  }
  .detail-pw-time {
    margin-left: auto;
  }
  .detail-pw-body {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px;
  }
  .detail-pw-body .mono {
    font-size: 15px;
    word-break: break-all;
    flex: 1;
    font-family: var(--font-mono, monospace);
    letter-spacing: 0.02em;
  }
  .detail-pw-actions {
    display: flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  /* TOTP 卡片 */
  .detail-totp-card {
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    overflow: hidden;
  }
  .detail-totp-card .detail-pw-head {
    border-bottom: 1px solid var(--border);
  }
  .totp-wrap {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 12px;
  }
  .totp-ring {
    flex-shrink: 0;
  }
  .totp-code {
    font-size: 22px;
    letter-spacing: 2px;
    flex: 1;
    font-family: var(--font-mono, monospace);
  }
  .detail-notes {
    margin: 0;
    padding: 10px 12px;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    font-family: inherit;
    font-size: 13px;
    line-height: 1.7;
    white-space: pre-wrap;
    word-break: break-word;
    color: var(--text);
  }
  .history-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
    max-height: 200px;
    overflow-y: auto;
  }
  .history-item {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 10px;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    font-size: 12.5px;
  }
  .history-item .mono {
    flex: 1;
    word-break: break-all;
    font-family: var(--font-mono, monospace);
  }
  .history-actions {
    display: flex;
    align-items: center;
    gap: 2px;
    flex-shrink: 0;
  }
  .detail-foot {
    flex-shrink: 0;
    display: flex;
    justify-content: flex-end;
    gap: 10px;
    margin-top: 0;
    padding-top: 12px;
    border-top: 1px solid var(--border);
  }

  .pk-sec-title {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .pk-add-toggle {
    margin-left: auto;
  }
  .pk-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 8px;
    border-radius: var(--radius-sm);
    background: var(--surface-solid);
    margin-bottom: 6px;
  }
  .pk-main {
    flex: 1;
    min-width: 0;
  }
  .pk-rp {
    display: block;
    font-size: 12.5px;
    font-weight: 500;
  }
  .pk-detail {
    display: block;
    font-size: 11px;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .pk-empty {
    font-size: 12px;
    color: var(--text-muted);
    line-height: 1.5;
  }
  .pk-add {
    margin-top: 8px;
    padding: 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
  }
  .pk-add label {
    display: block;
    font-size: 12px;
    color: var(--text-muted);
    margin: 6px 0 2px;
  }
  .pk-input {
    width: 100%;
    box-sizing: border-box;
    margin-top: 2px;
  }
  .pk-err {
    font-size: 12px;
    color: var(--danger);
    margin-top: 6px;
  }
  .pk-add-actions {
    display: flex;
    gap: 8px;
    margin-top: 10px;
  }
</style>
