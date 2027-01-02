<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "$lib/api";
  import type { Entry, HealthReport } from "$lib/types";
  import { PHISH_KIND_TEXT } from "$lib/types";
  import Icon from "$lib/components/common/Icon.svelte";
  import GlyphField from "$lib/components/common/GlyphField.svelte";
  import { estimateStrength } from "$lib/password-strength";
  import { prefersReducedMotion } from "svelte/motion";
  import { fade } from "svelte/transition";

  let { report, refreshTick, rotationDays, breachChecking, breachProgress, breachSkipped, onCheckBreaches, onclose, onAssistant, onRegenerate, onMerge }: {
    report: HealthReport;
    refreshTick: number;
    rotationDays: number;
    breachChecking: boolean;
    breachProgress: { done: number; total: number };
    /** V26：泄露检测中失败的组数（网络/限流），>0 时提示结果可能不完整 */
    breachSkipped: number;
    onCheckBreaches: () => void;
    onclose: () => void;
    onAssistant: (entry: Entry) => void;
    onRegenerate: (entry: Entry) => Promise<void>;
    onMerge?: () => void;
  } = $props();

  const initialTick = refreshTick;

  // 打开时才取全量明文（强度分布/换新需要 password），主列表不常驻明文；
  // V20：整库明文走 gated list_entries_full（hello_confirm 开启时验证一次，30s 宽限）
  let entries = $state<Entry[]>([]);
  onMount(async () => {
    try {
      entries = await api.listEntriesFull();
    } catch { /* 已锁定等失败时保持空列表 */ }
  });

  $effect(() => {
    if (refreshTick !== initialTick) {
      void (async () => {
        try {
          entries = await api.listEntriesFull();
        } catch { /* 已锁定等失败时保持空列表 */ }
      })();
    }
  });

  const byId = $derived(new Map(entries.map((e) => [e.id, e])));

  /** 已点开明文的重复组号集合（默认全打码） */
  let revealed = $state<Set<number>>(new Set());
  /** report 换新后 Rust 端组序任意（HashMap 组序不保证），同索引可能落到别的组，
      重置 revealed 关闭全部展开，防止刷新后把未请求组的明文暴露出来 */
  $effect(() => {
    void report.reused;
    revealed = new Set();
  });
  /** 打码：≤3 位全打点，否则前 3 位 + *** */
  function maskPw(pw: string): string {
    return pw.length <= 3 ? "•".repeat(pw.length) : pw.slice(0, 3) + "***";
  }
  function toggleReveal(gi: number) {
    const s = new Set(revealed);
    if (s.has(gi)) s.delete(gi);
    else s.add(gi);
    revealed = s;
  }

  const total = $derived(report.weak.length + report.reused.length + report.expired.length + report.pwned.length + report.phishing.length + report.insecure_http.length);
  const staleCount = $derived(report.stale.length);
  const similarCount = $derived(report.similar.length);

  // ── 密码强度分布（纯前端：estimateStrength 0-4 分桶；空密码不计）──
  const dist = $derived.by(() => {
    let strong = 0, mid = 0, weak = 0;
    for (const e of entries) {
      if (!e.password) continue;
      const s = estimateStrength(e.password).score;
      if (s >= 3) strong++;
      else if (s >= 1) mid++;
      else weak++;
    }
    return { strong, mid, weak };
  });
  const distTotal = $derived(dist.strong + dist.mid + dist.weak);
  const distStrongPct = $derived(distTotal > 0 ? Math.round((dist.strong / distTotal) * 100) : 0);
  const distMidPct = $derived(distTotal > 0 ? Math.round((dist.mid / distTotal) * 100) : 0);
  const distWeakPct = $derived(distTotal > 0 ? Math.max(0, 100 - distStrongPct - distMidPct) : 0);

  interface CardDef {
    key: string;
    icon: string;
    label: string;
    count: number;
    color: string;
    badge: string;
    actions: { label: string; action: () => void }[];
  }

  let expandedCard = $state<string | null>(null);
  let regenerating = $state<string | null>(null);
  let regenerateMsg = $state("");
  let bulkRegenerating = $state<string | null>(null);

  // ── 趋势数据 ──
  let trends = $state<Record<string, { prev: number; delta: number }>>({});
  function loadTrends() {
    try {
      const raw = localStorage.getItem("cipher.health-trends");
      const saved: Record<string, number> = raw ? JSON.parse(raw) : {};
      const now: Record<string, number> = {
        weak: report.weak.length,
        reused: report.reused.length,
        expired: report.expired.length,
        pwned: report.pwned.length,
        similar: report.similar.length,
        stale: report.stale.length,
      };
      const result: Record<string, { prev: number; delta: number }> = {};
      for (const k of Object.keys(now)) {
        const prev = saved[k] ?? now[k];
        result[k] = { prev, delta: now[k] - prev };
      }
      trends = result;
      // 保存本次快照
      localStorage.setItem("cipher.health-trends", JSON.stringify(now));
    } catch {
      trends = {};
    }
  }
  loadTrends();

  const REASONS: Record<string, string> = {
    too_short: "长度不足 8 位",
    in_common_list: "常见弱密码",
    all_digits: "纯数字",
    all_lowercase: "全小写字母",
  };

  /** 密码自上次变更起的天数（总年龄；spec ①：到期改述为未变更天数） */
  function ageDays(e: Entry): number {
    return Math.max(1, Math.floor(Date.now() / 1000 / 86_400) - Math.floor(e.password_changed_at / 86_400));
  }

  async function regenerate(e: Entry) {
    if (regenerating) return;
    regenerating = e.id;
    regenerateMsg = "";
    try {
      await onRegenerate(e);
      regenerateMsg = `已为「${e.title}」生成新密码`;
    } catch (err) {
      regenerateMsg = `换新失败：${String(err)}`;
    } finally {
      regenerating = null;
    }
  }

  async function regenerateAll(ids: string[], label: string) {
    if (bulkRegenerating) return;
    bulkRegenerating = label;
    regenerateMsg = "";
    let ok = 0, fail = 0;
    for (const id of ids) {
      const e = byId.get(id);
      if (!e) continue;
      try {
        await onRegenerate(e);
        ok++;
      } catch {
        fail++;
      }
    }
    regenerateMsg = fail === 0 ? `已为 ${ok} 个条目批量换新` : `${ok} 个成功，${fail} 个失败`;
    bulkRegenerating = null;
  }

  const cards = $derived<CardDef[]>([
    { key: "weak", icon: "alert", label: "弱密码", count: report.weak.length, color: "var(--health-weak)", badge: "danger",
      actions: report.weak.length > 0 ? [
        { label: "一键换新全部", action: () => void regenerateAll(report.weak.map((w) => w.id), "weak") },
      ] : [] },
    { key: "reused", icon: "copy", label: "重复密码", count: report.reused.length, color: "var(--health-reused)", badge: "warn",
      actions: report.reused.length > 0 ? [
        { label: "跳转到合并", action: () => { onMerge?.(); onclose(); } },
      ] : [] },
    { key: "similar", icon: "dice", label: "相似密码", count: similarCount, color: "var(--health-similar)", badge: "info",
      actions: [] },
    { key: "expired", icon: "clock", label: "久未变更", count: report.expired.length, color: "var(--health-expired)", badge: "warn",
      actions: report.expired.length > 0 ? [
        { label: "一键换新全部", action: () => void regenerateAll(report.expired, "expired") },
      ] : [] },
    { key: "stale", icon: "snow", label: "冷门条目", count: staleCount, color: "var(--health-stale)", badge: "info",
      actions: [] },
    { key: "pwned", icon: "alert", label: "HIBP 泄露", count: report.pwned.length, color: "var(--health-pwned)", badge: "danger",
      actions: report.pwned.length > 0 ? [
        { label: "一键换新全部", action: () => void regenerateAll(report.pwned, "pwned") },
      ] : [] },
    { key: "phishing", icon: "alert", label: "仿冒域名", count: report.phishing.length, color: "var(--health-weak)", badge: "danger",
      actions: [] },
    { key: "http", icon: "alert", label: "HTTP 明文站点", count: report.insecure_http.length, color: "var(--health-pwned)", badge: "danger",
      actions: [] },
    { key: "no2fa", icon: "shield", label: "未启用两步验证", count: report.no2fa.length, color: "var(--health-stale)", badge: "info",
      actions: [] },
  ]);
</script>

<div class="modal-backdrop" out:fade={{ duration: prefersReducedMotion.current ? 0 : 150 }}>
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="modal health-modal" onclick={(e) => e.stopPropagation()}>
    <div class="modal-head">
      <div class="modal-eyebrow" aria-hidden="true">HEALTH · 健康报告</div>
      <h2>安全仪表盘</h2>
      <button class="btn-icon" title="关闭" onclick={onclose}><Icon name="x" size={15} /></button>
    </div>

    <div class="health-summary">
      <GlyphField seed={41} />
      <div
        class="health-score"
        class:score-ok={report.score >= 80}
        class:score-warn={report.score >= 60 && report.score < 80}
        class:score-bad={report.score < 60}
      >
        <span class="health-score-num">{report.score}</span>
        <span class="health-score-label">健康分</span>
      </div>
      <div class="strength-dist">
        {#if distTotal > 0}
          <div class="strength-bar" title="强 {dist.strong} · 一般 {dist.mid} · 弱 {dist.weak}">
            <span class="str-strong" style="width: {distStrongPct}%"></span>
            <span class="str-mid" style="width: {distMidPct}%"></span>
            <span class="str-weak" style="width: {distWeakPct}%"></span>
          </div>
          <div class="strength-legend">
            <span class="lg-strong">强 {dist.strong}</span>
            <span class="lg-mid">一般 {dist.mid}</span>
            <span class="lg-weak">弱 {dist.weak}</span>
          </div>
        {:else}
          <span class="health-hint">暂无密码条目</span>
        {/if}
      </div>
    </div>

    <div class="health-toolbar">
      <button class="btn-secondary" onclick={onCheckBreaches} disabled={breachChecking}>
        {#if breachChecking}
          ⟳ 正在检测… {breachProgress.done}/{breachProgress.total}
        {:else}
          检测泄露密码
        {/if}
      </button>
      {#if total > 0}
        <span class="health-total">{total} 个问题需要处理</span>
      {:else if staleCount > 0 || similarCount > 0 || report.no2fa.length > 0}
        <span class="health-total">有建议项，详见下方卡片</span>
      {:else}
        <span class="health-total health-clean-label"><Icon name="check-circle" size={14} /> 密码库很健康</span>
      {/if}
    </div>
    {#if breachSkipped > 0}
      <span class="health-hint">检测结果可能不完整（{breachSkipped} 组请求失败），请检查网络后重试</span>
    {/if}

    {#if regenerateMsg}
      <div class="health-msg" role="status" aria-live="polite">{regenerateMsg}</div>
    {/if}

    <div class="health-cards">
      {#each cards as card (card.key)}
        {#if card.count > 0 || card.key === "stale" || card.key === "similar" || card.key === "no2fa"}
          <div class="hc-card" class:expanded={expandedCard === card.key} style="--card-color: {card.color}">
            <div class="hc-header" role="button" tabindex="0" onclick={() => expandedCard = expandedCard === card.key ? null : card.key} onkeydown={(e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); expandedCard = expandedCard === card.key ? null : card.key; } }}>
              <div class="hc-left">
                <Icon name={card.icon} size={18} />
                <span class="hc-label">{card.label}</span>
              </div>
              <div class="hc-right">
                <span class="hc-count">{card.count}</span>
                {#if trends[card.key] && trends[card.key].delta !== 0}
                  <span class="hc-trend" class:up={trends[card.key].delta > 0} class:down={trends[card.key].delta < 0}>
                    {trends[card.key].delta > 0 ? "▲" : "▼"}{Math.abs(trends[card.key].delta)}
                  </span>
                {/if}
                <span class="hc-arrow">{expandedCard === card.key ? "▾" : "▸"}</span>
              </div>
            </div>

            {#if expandedCard === card.key}
              <div class="hc-body">
                {#if card.key === "weak"}
                  {#each report.weak as w (w.id)}
                    {@const e = byId.get(w.id)}
                    {#if e}
                      <div class="hc-item">
                        <div class="hc-item-main">
                          <span class="hc-item-title">{e.title}</span>
                          <span class="hc-item-reason">{REASONS[w.reason] ?? "未知问题"}</span>
                        </div>
                        <button class="btn-secondary btn-icon" title="修改密码" onclick={() => onAssistant(e)}>
                          <Icon name="pencil" size={13} />
                        </button>
                        <button class="btn-secondary btn-icon" title="一键换新" disabled={regenerating !== null} onclick={() => void regenerate(e)}>
                          {#if regenerating === e.id}
                            <span class="spin">⟳</span>
                          {:else}
                            <Icon name="dice" size={13} />
                          {/if}
                        </button>
                      </div>
                    {/if}
                  {/each}
                {:else if card.key === "reused"}
                  {#each report.reused as group, gi (gi)}
                    {@const e = byId.get(group[0])}
                    {#if e}
                      {@const pw = e.password ?? ""}
                      <div class="hc-item">
                        <div class="hc-item-main">
                          <span class="hc-item-title">同密码 × {group.length}</span>
                          <div class="hc-item-pw">
                            <code class="mono">{revealed.has(gi) ? pw : maskPw(pw)}</code>
                            <button class="btn-ghost btn-icon" title={revealed.has(gi) ? "隐藏密码" : "显示密码"} onclick={() => toggleReveal(gi)}>
                              <Icon name={revealed.has(gi) ? "eye-off" : "eye"} size={13} />
                            </button>
                          </div>
                          <span class="hc-item-reason">{group.map((id) => byId.get(id)?.title ?? "?").join("、")}</span>
                        </div>
                        <button class="btn-secondary btn-icon" title="修改密码" onclick={() => onAssistant(e)}>
                          <Icon name="pencil" size={13} />
                        </button>
                      </div>
                    {/if}
                  {/each}
                {:else if card.key === "similar"}
                  {#each report.similar as group, gi (gi)}
                    {@const e = byId.get(group[0])}
                    {#if e}
                      <div class="hc-item">
                        <div class="hc-item-main">
                          <span class="hc-item-title">相似密码组 × {group.length}</span>
                          <span class="hc-item-reason">{group.map((id) => byId.get(id)?.title ?? "?").join("、")}</span>
                        </div>
                        <button class="btn-secondary btn-icon" title="修改密码" onclick={() => onAssistant(e)}>
                          <Icon name="pencil" size={13} />
                        </button>
                      </div>
                    {/if}
                  {/each}
                {:else if card.key === "expired"}
                  {#each report.expired as id (id)}
                    {@const e = byId.get(id)}
                    {#if e}
                      <div class="hc-item">
                        <div class="hc-item-main">
                          <span class="hc-item-title">{e.title}</span>
                          <span class="hc-item-reason">已 {ageDays(e)} 天未变更</span>
                        </div>
                        <button class="btn-secondary btn-icon" title="修改密码" onclick={() => onAssistant(e)}>
                          <Icon name="pencil" size={13} />
                        </button>
                      </div>
                    {/if}
                  {/each}
                {:else if card.key === "stale"}
                  {#each report.stale as id (id)}
                    {@const e = byId.get(id)}
                    {#if e}
                      <div class="hc-item">
                        <div class="hc-item-main">
                          <span class="hc-item-title">{e.title}</span>
                          <span class="hc-item-reason">{(Date.now() - e.last_used_at * 1000) > 0 ? `${Math.floor((Date.now() - e.last_used_at * 1000) / 86400000)} 天未使用` : ""}</span>
                        </div>
                      </div>
                    {/if}
                  {/each}
                {:else if card.key === "pwned"}
                  <p class="health-hint">这些密码出现在已知的数据泄露中（来源：<a href="https://haveibeenpwned.com" target="_blank" rel="noopener">Have I Been Pwned</a>），建议立即更换。</p>
                  {#each report.pwned as id}
                    {@const e = byId.get(id)}
                    {#if e}
                      <div class="hc-item">
                        <span class="hc-item-title">{e.title}</span>
                        <button class="btn-secondary" disabled={regenerating !== null} onclick={() => void regenerate(e)}>
                          {regenerating === e.id ? "正在换新..." : "一键换新"}
                        </button>
                      </div>
                    {/if}
                  {/each}
                {:else if card.key === "phishing"}
                  <p class="health-hint">这些条目的网址疑似仿冒常用站点（纯本地检测，不上传任何数据）。打开前请仔细核对域名。</p>
                  {#each report.phishing as p}
                    {@const e = byId.get(p.entry_id)}
                    {#if e}
                      <div class="hc-item">
                        <div class="hc-item-main">
                          <span class="hc-item-title">{e.title}</span>
                          <span class="hc-item-reason">{p.url} · 仿冒 {p.trusted}（{PHISH_KIND_TEXT[p.kind]}）</span>
                        </div>
                      </div>
                    {/if}
                  {/each}
                {:else if card.key === "http"}
                  <p class="health-hint">这些登录条目使用 HTTP 明文协议传输密码，中间人可窃听。建议站点启用 HTTPS 后更新网址。</p>
                  {#each report.insecure_http as id}
                    {@const e = byId.get(id)}
                    {#if e}
                      <div class="hc-item">
                        <div class="hc-item-main">
                          <span class="hc-item-title">{e.title}</span>
                          <span class="hc-item-reason">{e.url}</span>
                        </div>
                      </div>
                    {/if}
                  {/each}
                {:else if card.key === "no2fa"}
                  <p class="health-hint">这些登录条目未启用两步验证（TOTP）。建议为重要账号启用（在条目详情中添加 TOTP 密钥）。</p>
                  {#each report.no2fa as id}
                    {@const e = byId.get(id)}
                    {#if e}
                      <div class="hc-item">
                        <div class="hc-item-main">
                          <span class="hc-item-title">{e.title}</span>
                          <span class="hc-item-reason">{e.url}</span>
                        </div>
                      </div>
                    {/if}
                  {/each}
                {/if}
                {#if card.actions.length > 0}
                  <div class="hc-actions">
                    {#each card.actions as a}
                      <button class="btn-secondary" onclick={a.action} disabled={bulkRegenerating !== null}>
                        {bulkRegenerating === card.key ? "正在换新..." : a.label}
                      </button>
                    {/each}
                  </div>
                {/if}
              </div>
            {/if}
          </div>
        {/if}
      {/each}
    </div>
  </div>
</div>

<style>
  .health-modal {
    min-width: min(480px, 92%);
    max-width: min(600px, 92%);
  }
  .health-toolbar {
    display: flex;
    align-items: center;
    gap: 12px;
    margin: 14px 0;
  }
  .health-total {
    font-size: 12.5px;
    color: var(--text-muted);
  }
  .health-clean-label {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--success);
    font-weight: 500;
  }
  .health-cards {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .hc-card {
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--surface);
    overflow: hidden;
    transition: box-shadow 0.15s;
  }
  .hc-card:hover {
    box-shadow: 0 1px 4px rgba(0,0,0,0.06);
  }
  .hc-card.expanded {
    border-color: var(--card-color, var(--border));
    box-shadow: 0 0 0 1px var(--card-color, transparent);
  }
  .hc-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 10px 14px;
    cursor: pointer;
    user-select: none;
    transition: background 0.12s;
  }
  .hc-header:hover {
    background: var(--surface-hover);
  }
  .hc-left {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--card-color, var(--text));
  }
  .hc-label {
    font-size: 13.5px;
    font-weight: 500;
  }
  .hc-right {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .hc-count {
    font-size: 18px;
    font-weight: 700;
    color: var(--card-color, var(--text));
    min-width: 24px;
    text-align: center;
  }
  .hc-trend {
    font-size: 11px;
    font-weight: 600;
    padding: 1px 5px;
    border-radius: 8px;
  }
  .hc-trend.down {
    color: var(--success);
    background: color-mix(in srgb, var(--success) 10%, transparent);
  }
  .hc-trend.up {
    color: var(--health-pwned);
    background: color-mix(in srgb, var(--health-pwned) 10%, transparent);
  }
  .hc-arrow {
    font-size: 11px;
    color: var(--text-muted);
  }
  .hc-body {
    border-top: 1px solid var(--border);
    padding: 8px 14px 10px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .hc-item {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 8px;
    border-radius: var(--radius-sm);
    background: var(--surface-solid);
  }
  .hc-item-main {
    flex: 1;
    min-width: 0;
  }
  .hc-item-title {
    display: block;
    font-size: 12.5px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .hc-item-reason {
    display: block;
    font-size: 11px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .hc-item-pw {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 3px 0;
    font-size: 12px;
  }
  .hc-item-pw code {
    background: var(--surface-solid);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    padding: 2px 8px;
    color: var(--text);
    max-width: 200px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .hc-actions {
    display: flex;
    gap: 6px;
    margin-top: 4px;
  }
  .hc-actions :global(.btn-secondary) {
    font-size: 11.5px;
    padding: 5px 10px;
  }
  .health-hint {
    font-size: 12px;
    color: var(--text-muted);
    line-height: 1.5;
    margin: 0;
  }
  .health-hint a {
    color: var(--accent-text);
    text-decoration: none;
  }
  .health-hint a:hover {
    text-decoration: underline;
  }
  .health-msg {
    font-size: 12.5px;
    color: var(--success);
    background: color-mix(in srgb, var(--success) 10%, transparent);
    border: 1px solid color-mix(in srgb, var(--success) 30%, transparent);
    border-radius: var(--radius-md);
    padding: 8px 12px;
    animation: error-in 0.25s ease both;
    margin-bottom: 10px;
  }
  .spin {
    display: inline-block;
    animation: spin 0.9s linear infinite;
  }
  .health-summary {
    display: flex;
    align-items: center;
    gap: 16px;
    margin: 14px 0;
  }
  .health-score {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    width: 68px;
    height: 68px;
    border-radius: 50%;
    flex-shrink: 0;
  }
  .health-score.score-ok {
    color: var(--success);
    background: color-mix(in srgb, var(--success) 12%, transparent);
    border: 2px solid var(--success);
  }
  .health-score.score-warn {
    color: var(--health-reused);
    background: color-mix(in srgb, var(--health-reused) 12%, transparent);
    border: 2px solid var(--health-reused);
  }
  .health-score.score-bad {
    color: var(--health-pwned);
    background: color-mix(in srgb, var(--health-pwned) 12%, transparent);
    border: 2px solid var(--health-pwned);
  }
  .health-score-num {
    font-size: 22px;
    font-weight: 700;
    line-height: 1;
  }
  .health-score-label {
    font-size: 10.5px;
    opacity: 0.75;
    margin-top: 2px;
  }
  .strength-dist {
    flex: 1;
    min-width: 0;
  }
  .strength-bar {
    display: flex;
    height: 8px;
    border-radius: 4px;
    overflow: hidden;
    gap: 2px;
  }
  .str-strong { background: var(--success); }
  .str-mid { background: var(--health-reused); }
  .str-weak { background: var(--health-pwned); }
  .strength-legend {
    display: flex;
    gap: 12px;
    margin-top: 6px;
    font-size: 11px;
    color: var(--text-muted);
  }
  .strength-legend .lg-strong { color: var(--success); }
  .strength-legend .lg-mid { color: var(--health-reused); }
  .strength-legend .lg-weak { color: var(--health-pwned); }
</style>
