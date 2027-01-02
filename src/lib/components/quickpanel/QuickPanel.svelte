<script lang="ts">
  import { onMount } from "svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { api } from "$lib/api";
  import { GateActions, runProtectedAction } from "$lib/components/common/sensitive-action";
  import { pinyinKeys } from "$lib/pinyin";
  import { siteMonogram } from "$lib/site-icons";
  import Icon from "$lib/components/common/Icon.svelte";
  import GlyphField from "$lib/components/common/GlyphField.svelte";
  import { fuzzyMatch } from "$lib/fuzzy";
  import type { SafeEntry, PhishFinding } from "$lib/types";
  import { PHISH_KIND_TEXT } from "$lib/types";

  let { locked, clipboardSeconds, onclose }: {
    locked: boolean;
    clipboardSeconds: number;
    onclose: () => void;
  } = $props();

  /** V47：数据源用脱敏 SafeEntry（searchEntries("")），面板不再持有明文密码/TOTP 密钥 */
  let entries: SafeEntry[] = $state([]);
  let query = $state("");
  let idx = $state(0);
  let catFilter = $state("");
  let root: HTMLDivElement | undefined;
  let phishTarget: SafeEntry | null = $state(null);
  let phishFinding: PhishFinding | null = $state(null);
  /** 仿冒检测失败（按「未知」处理，fail-closed：不静默复制） */
  let phishError = $state(false);

  const cats = $derived.by(() => {
    const s = new Set<string>();
    for (const e of entries) for (const c of e.categories) if (c) s.add(c);
    return [...s].sort();
  });

  const results = $derived.by(() => {
    const q = query.trim().toLowerCase();
    const list = catFilter ? entries.filter((e) => e.categories.includes(catFilter)) : entries;
    // 空查询时展示最近使用的条目（而非固定前几条）
    if (!q) return [...list].sort((a, b) => b.last_used_at - a.last_used_at).slice(0, 8);
    const qAscii = /^[a-z0-9]+$/.test(q);
    return list
      .filter((e) => {
        if (
          e.title.toLowerCase().includes(q) ||
          e.username.toLowerCase().includes(q) ||
          e.url.toLowerCase().includes(q)
        ) {
          return true;
        }
        if (qAscii) {
          const { full, initial } = pinyinKeys(e.title);
          if (full.includes(q) || initial.includes(q)) return true;
        }
        return fuzzyMatch(e.title, q) || fuzzyMatch(e.username, q) || fuzzyMatch(e.url, q);
      })
      .slice(0, 8);
  });

  onMount(() => {
    if (!locked) void api.searchEntries("").then((l) => (entries = l));
    document.body.appendChild(root!);
    // portal 挂载后聚焦搜索框
    requestAnimationFrame(() => {
      root?.querySelector<HTMLInputElement>(".quick-input")?.focus();
    });
    const onGlobalKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onclose();
    };
    window.addEventListener("keydown", onGlobalKey);
    return () => {
      window.removeEventListener("keydown", onGlobalKey);
      if (root?.parentElement) root.parentElement.removeChild(root);
    };
  });

  async function pick(e: SafeEntry) {
    // F31：复制密码前先做仿冒检测；检测失败按「未知」处理，fail-closed 不静默复制
    const f = await api.phishCheck(e.id).catch(() => {
      phishTarget = e;
      phishError = true;
      phishFinding = null;
      return null;
    });
    if (f) {
      phishTarget = e;
      phishFinding = f;
      return;
    }
    if (phishError) return; // 已进入确认框
    await copyAndClose(e, true);
  }

  async function copyAndClose(e: SafeEntry, openSite: boolean) {
    // V47：复制统一走后端 copy_password——hello_confirm 开启时后端强制生物验证，
    // 定时清除与 last_used_at 刷新也由后端完成，与主界面卡片同一验证门。
    try {
      // Task 3：生物验证失败时经主密码回退确认换一次性令牌，仅重试一次；取消则维持原语义
      await runProtectedAction(GateActions.copyPassword, (t) => api.copyPassword(e.id, t));
    } catch {
      return; // 验证取消/复制失败：不关闭面板、不打开网站
    }
    api.notifyCopied("密码", clipboardSeconds);
    onclose();
    // 回车 = 复制并跳转；仿冒确认路径只复制、不自动打开
    if (openSite && e.url) {
      try {
        await openUrl(e.url);
      } catch {
        // 打开失败不影响复制结果
      }
    }
  }

  async function confirmPhish() {
    const e = phishTarget;
    phishTarget = null;
    phishFinding = null;
    phishError = false;
    if (e) await copyAndClose(e, false); // 用户确认后仅复制，不自动打开仿冒网址
  }

  /** Ctrl+Enter：复制该条目的 TOTP 验证码（若有） */
  async function pickTotp(e: SafeEntry) {
    if (!e.has_totp) return;
    try {
      await api.copyTotp(e.id);
      api.notifyCopied("验证码", 30);
      onclose();
    } catch {
      // 复制失败保持面板打开
    }
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape") {
      onclose();
      return;
    }
    const n = Math.max(results.length, 1);
    if (e.key === "ArrowDown") {
      idx = (idx + 1) % n;
      e.preventDefault();
    } else if (e.key === "ArrowUp") {
      idx = (idx - 1 + n) % n;
      e.preventDefault();
    } else if (e.key === "Enter" && results[idx]) {
      if (e.ctrlKey || e.metaKey) {
        void pickTotp(results[idx]);
      } else {
        void pick(results[idx]);
      }
    }
  }

  function initial(e: SafeEntry): string {
    const t = e.title.trim();
    if (t) return t.charAt(0);
    try {
      const u = new URL(e.url).hostname;
      return u.charAt(0).toUpperCase();
    } catch {
      return "?";
    }
  }
</script>

<div bind:this={root} class="quick-backdrop">
  <div class="quick-panel" role="dialog" aria-label="快速查找密码" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.stopPropagation()}>
    {#if locked}
      <div class="quick-locked">
        <GlyphField seed={23} />
        <div class="quick-locked-icon"><Icon name="lock" size={28} /></div>
        <div>保险库已锁定，请先在主界面解锁</div>
        <button class="btn-secondary" onclick={onclose}>知道了</button>
      </div>
    {:else}
      <input
        class="quick-input"
        placeholder="搜索标题 / 用户名 / 网址，回车复制密码…"
        bind:value={query}
        onkeydown={onKey}
        oninput={() => (idx = 0)}
      />
      {#if cats.length > 0}
        <div class="quick-cats">
          <button class="quick-cat-chip" class:active={catFilter === ""} onclick={() => { catFilter = ""; idx = 0; }}>全部</button>
          {#each cats as c}
            <button class="quick-cat-chip" class:active={catFilter === c} onclick={() => { catFilter = catFilter === c ? "" : c; idx = 0; }}>{c}</button>
          {/each}
        </div>
      {/if}
      <div class="quick-list">
        {#if results.length === 0}
          <div class="quick-empty">没有匹配的条目</div>
        {:else}
          {#each results as e, i (e.id)}
            <div
              class="quick-item"
              class:selected={i === idx}
              role="button"
              tabindex="0"
              onmouseenter={() => (idx = i)}
              onclick={() => void pick(e)}
              onkeydown={(ev) => { if (ev.key === 'Enter' || ev.key === ' ') { ev.preventDefault(); void pick(e); } }}
            >
              <span class="quick-badge">{siteMonogram(e.title, e.url) ?? initial(e)}</span>
              <span class="quick-title">{e.title}</span>
              {#if e.favorite}<span class="quick-star" title="星标"><Icon name="star-filled" size={11} /></span>{/if}
              {#if e.has_totp}<span class="quick-totp" title="含两步验证码，Ctrl+Enter 复制">⏱</span>{/if}
              {#each e.categories as c}<span class="quick-cat">{c}</span>{/each}
              {#if e.username}<span class="quick-meta">{e.username}</span>{/if}
              {#if e.url}<span class="quick-meta quick-url">{e.url}</span>{/if}
            </div>
          {/each}
        {/if}
      </div>
      <div class="quick-hint">↑↓ 选择 · Enter 复制密码并打开 · Ctrl+Enter 复制验证码 · Esc 关闭</div>
    {/if}
  </div>
  {#if (phishFinding || phishError) && phishTarget}
    <!-- svelte-ignore a11y_interactive_supports_focus, a11y_click_events_have_key_events -->
    <div class="quick-phish" role="alertdialog" onclick={(e) => e.stopPropagation()}>
      {#if phishError}
        <p>⚠️ 无法完成仿冒检测，仍要复制密码吗？</p>
      {:else if phishFinding}
        <p>
          ⚠️ 该网址（{phishFinding.url}）疑似仿冒「{phishFinding.trusted}」——
          {PHISH_KIND_TEXT[phishFinding.kind]}，很可能是钓鱼站点。仍要复制密码吗？
        </p>
      {/if}
      <div class="quick-phish-actions">
        <button class="btn-secondary" onclick={() => (phishTarget = null, phishFinding = null, phishError = false)}>取消</button>
        <button class="btn-danger" onclick={confirmPhish}>仍要复制</button>
      </div>
    </div>
  {/if}
</div>

<style>
  .quick-backdrop {
    position: fixed;
    inset: 0;
    z-index: 1100;
    background: rgba(8, 8, 14, 0.45);
    display: flex;
    justify-content: center;
    align-items: flex-start;
    padding-top: 15vh;
  }
  .quick-panel {
    width: 480px;
    max-width: calc(100vw - 32px);
    background: linear-gradient(var(--skin-surface-overlay), var(--skin-surface-overlay)), var(--surface-elevated);
    border: 1px solid var(--border);
    border-radius: 14px;
    box-shadow: var(--shadow-lg);
    overflow: hidden;
    display: flex;
    flex-direction: column;
  }
  .quick-input {
    width: 100%;
    border: 1px solid var(--border);
    outline: none;
    background: var(--field);
    color: var(--text);
    padding: 14px 16px;
    font-size: 15px;
    border-bottom: 1px solid var(--border);
  }
  .quick-input:focus-visible {
    outline: none;
    border-color: var(--accent-text);
    box-shadow: var(--focus-ring);
  }
  .quick-input::placeholder {
    color: var(--text-dim);
  }
  .quick-cats {
    display: flex;
    gap: 6px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--border);
    flex-wrap: wrap;
  }
  .quick-cat-chip {
    padding: 3px 10px;
    border-radius: 999px;
    border: 1px solid var(--border);
    background: transparent;
    color: var(--text-dim);
    font-size: 12px;
    cursor: pointer;
    flex-shrink: 0;
  }
  .quick-cat-chip.active {
    background: var(--accent-soft);
    border-color: var(--accent-text);
    color: var(--accent-text);
  }
  .quick-list {
    max-height: 320px;
    overflow-y: auto;
    padding: 6px;
  }
  .quick-item {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 10px;
    border-radius: 8px;
    cursor: pointer;
    font-size: 14px;
  }
  .quick-item.selected {
    background: var(--accent-soft);
  }
  .quick-badge {
    width: 26px;
    height: 26px;
    border-radius: 50%;
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 13px;
    flex-shrink: 0;
    background: linear-gradient(135deg, var(--accent), var(--accent-hover));
    color: #fff;
  }
  .quick-title {
    font-weight: 400;
    letter-spacing: 0.02em;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .quick-cat {
    font-size: 11px;
    color: var(--accent-text);
    background: var(--accent-soft);
    padding: 1px 8px;
    border-radius: 999px;
    white-space: nowrap;
    flex-shrink: 0;
  }
  .quick-star {
    color: var(--warn);
    font-size: 12px;
    flex-shrink: 0;
  }
  .quick-totp {
    font-size: 12px;
    opacity: 0.7;
    flex-shrink: 0;
  }
  .quick-meta {
    color: var(--text-dim);
    font-size: 12px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 160px;
  }
  .quick-url {
    margin-left: auto;
  }
  .quick-empty {
    padding: 24px;
    text-align: center;
    color: var(--text-muted);
    font-size: 13px;
  }
  .quick-hint {
    padding: 8px 16px;
    border-top: 1px solid var(--border);
    color: var(--text-dim);
    font-size: 12px;
    text-align: center;
  }
  .quick-locked {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 12px;
    padding: 36px 24px;
    color: var(--text);
    font-size: 14px;
    text-align: center;
  }
  .quick-locked-icon {
    font-size: 30px;
  }
  .quick-phish {
    position: fixed;
    inset: 0;
    z-index: 1200;
    background: rgba(0, 0, 0, 0.68);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    padding: 24px;
  }
  .quick-phish p {
    background: var(--surface-solid);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg) var(--radius-lg) 0 0;
    box-shadow: var(--shadow-lg);
    padding: 22px 24px;
    margin: 0;
    color: var(--text);
    font-size: 14px;
    line-height: 1.6;
    max-width: 420px;
  }
  .quick-phish-actions {
    background: var(--surface-solid);
    border: 1px solid var(--border);
    border-top: none;
    border-radius: 0 0 var(--radius-lg) var(--radius-lg);
    box-shadow: var(--shadow-lg);
    padding: 12px 24px;
    display: flex;
    gap: 10px;
    justify-content: flex-end;
    max-width: 420px;
  }
</style>
