<script lang="ts">
  import { onDestroy } from "svelte";
  import { api } from "$lib/api";
  import { GateActions, runProtectedAction } from "$lib/components/common/sensitive-action";
  import type { SafeEntry } from "$lib/types";
  import Icon from "$lib/components/common/Icon.svelte";
  import {
    buildReusedPasswordGroups,
    countReusedEntries,
    type ReusedPasswordGroup,
  } from "$lib/reused-password-groups";

  let { groups, entries, onOpenEntry }: {
    groups: string[][] | null;
    entries: SafeEntry[];
    onOpenEntry: (entry: SafeEntry) => void;
  } = $props();

  const MASK = "••••••";
  const visibleGroups = $derived(groups ? buildReusedPasswordGroups(groups, entries) : []);
  const involvedCount = $derived(countReusedEntries(visibleGroups));
  let revealed = $state<Set<string>>(new Set());
  /** V20：每组按需取首个成员明文（get_entry 走门），不再整库拉明文 */
  let revealedPw = $state<Map<string, string>>(new Map());
  let loadingKey = $state<string | null>(null);
  let error = $state("");
  let requestVersion = 0;
  let disposed = false;

  $effect(() => {
    void groups;
    requestVersion += 1;
    revealed = new Set();
    revealedPw = new Map();
    loadingKey = null;
    error = "";
  });

  onDestroy(() => {
    disposed = true;
    requestVersion += 1;
    revealed = new Set();
    revealedPw = new Map();
  });

  function isRevealed(key: string): boolean {
    return revealed.has(key);
  }

  function passwordFor(group: ReusedPasswordGroup): string {
    if (!isRevealed(group.key)) return MASK;
    return revealedPw.get(group.key) ?? MASK;
  }

  async function toggleReveal(group: ReusedPasswordGroup) {
    if (isRevealed(group.key)) {
      const next = new Set(revealed);
      next.delete(group.key);
      revealed = next;
      return;
    }

    if (!revealedPw.has(group.key)) {
      const version = requestVersion;
      loadingKey = group.key;
      error = "";
      try {
        // Task 3：生物验证失败走主密码回退确认（仅重试一次）
        const full = await runProtectedAction(GateActions.getEntry, (t) =>
          api.getEntry(group.entries[0].id, t));
        if (disposed || version !== requestVersion) return;
        revealedPw = new Map(revealedPw).set(group.key, full.password);
      } catch {
        if (!disposed && version === requestVersion) {
          error = "密码读取失败，请确认保险库未锁定";
        }
        return;
      } finally {
        if (!disposed && version === requestVersion) loadingKey = null;
      }
    }

    if (disposed) return;
    revealed = new Set(revealed).add(group.key);
  }
</script>

<section class="reused-page" aria-labelledby="reused-title">
  <header class="reused-header">
    <div>
      <h2 id="reused-title">重复密码</h2>
      {#if groups !== null}
        <p>{visibleGroups.length} 组、涉及 {involvedCount} 个条目</p>
      {/if}
    </div>
  </header>

  {#if groups === null}
    <div class="reused-state" role="status">
      <Icon name="alert" size={40} />
      <strong>暂时无法读取重复密码报告</strong>
      <span>请稍后刷新保险库再试</span>
    </div>
  {:else if visibleGroups.length === 0}
    <div class="reused-state" role="status">
      <Icon name="check" size={40} />
      <strong>没有重复使用的密码</strong>
      <span>每个条目都在使用独立密码</span>
    </div>
  {:else}
    <div class="reused-list">
      {#each visibleGroups as group (group.key)}
        <article class="reused-group">
          <header class="reused-group-head">
            <div>
              <span class="reused-label">重复密码</span>
              <code>{passwordFor(group)}</code>
            </div>
            <div class="reused-group-actions">
              <span>{group.entries.length} 个条目</span>
              <button
                type="button"
                class="btn-icon"
                aria-label={isRevealed(group.key) ? "隐藏重复密码" : "显示重复密码"}
                title={isRevealed(group.key) ? "隐藏重复密码" : "显示重复密码"}
                disabled={loadingKey !== null}
                onclick={() => void toggleReveal(group)}
              >
                <Icon name={isRevealed(group.key) ? "eye-off" : "eye"} size={16} />
              </button>
            </div>
          </header>
          <div class="reused-members">
            {#each group.entries as entry (entry.id)}
              <button type="button" class="reused-member" onclick={() => onOpenEntry(entry)}>
                <span class="reused-member-title">{entry.title || "（无标题）"}</span>
                <span>{entry.username || "无用户名"}</span>
                {#if entry.url}<span class="reused-url">{entry.url}</span>{/if}
                <Icon name="chevron-right" size={15} />
              </button>
            {/each}
          </div>
        </article>
      {/each}
    </div>
  {/if}

  {#if error}<p class="reused-error" role="alert">{error}</p>{/if}
</section>

<style>
  .reused-page { height: 100%; overflow: auto; padding: 28px 32px 40px; }
  .reused-header { display: flex; align-items: center; justify-content: space-between; margin-bottom: 18px; }
  .reused-header h2 { margin: 0; font-size: 22px; }
  .reused-header p { margin: 6px 0 0; color: var(--muted); font-size: 13px; }
  .reused-list { display: grid; gap: 14px; }
  .reused-group { overflow: hidden; border: 1px solid var(--border); border-radius: 14px; background: var(--surface); }
  .reused-group-head { display: flex; align-items: center; justify-content: space-between; gap: 16px; padding: 14px 16px; border-bottom: 1px solid var(--border); }
  .reused-group-head > div, .reused-group-actions { display: flex; align-items: center; gap: 10px; }
  .reused-label { color: var(--muted); font-size: 12px; }
  .reused-group code { color: var(--text); font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
  .reused-group-actions > span { color: var(--muted); font-size: 12px; }
  .reused-members { display: grid; }
  .reused-member { display: grid; grid-template-columns: minmax(140px, 1fr) minmax(140px, 1fr) minmax(180px, 1.4fr) auto; align-items: center; gap: 14px; width: 100%; padding: 12px 16px; border: 0; border-top: 1px solid var(--border); background: transparent; color: var(--text); text-align: left; cursor: pointer; }
  .reused-member:first-child { border-top: 0; }
  .reused-member:hover, .reused-member:focus-visible { background: var(--surface-hover); outline: none; }
  .reused-member-title { font-weight: 650; }
  .reused-member > span:not(.reused-member-title), .reused-url { overflow: hidden; color: var(--muted); text-overflow: ellipsis; white-space: nowrap; }
  .reused-state { display: grid; justify-items: center; gap: 8px; min-height: 320px; align-content: center; color: var(--muted); text-align: center; }
  .reused-state strong { color: var(--text); font-size: 16px; }
  .reused-error { margin: 12px 0 0; color: var(--danger); font-size: 13px; }

  @media (max-width: 768px) {
    .reused-page { padding: 64px 16px 28px; }
    .reused-group-head { flex-direction: column; align-items: stretch; }
    .reused-group-head > div { min-width: 0; }
    .reused-group-head > div:first-child { flex-wrap: wrap; }
    .reused-group code { min-width: 0; overflow-wrap: anywhere; white-space: normal; }
    .reused-group-actions { justify-content: space-between; }
    .reused-member { grid-template-columns: 1fr auto; gap: 5px 12px; }
    .reused-member > span { grid-column: 1; white-space: normal; overflow-wrap: anywhere; }
    .reused-member > :global(svg) { grid-column: 2; grid-row: 1 / span 3; }
  }
</style>
