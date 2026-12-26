<script lang="ts">
  import { onMount } from "svelte";
  import { prefersReducedMotion } from "svelte/motion";
  import { fade } from "svelte/transition";
  import { api } from "$lib/api";
  import { GateActions, runProtectedAction } from "$lib/components/common/sensitive-action";
  import type { SafeEntry } from "$lib/types";
  import Icon from "$lib/components/common/Icon.svelte";
  import { aggregateDomain } from "$lib/domain";

  let { onclose, onMerged }: {
    onclose: () => void;
    /** 合并成功后回调（父级刷新条目列表） */
    onMerged: () => void;
  } = $props();

  interface DupGroup {
    domain: string;
    username: string;
    entries: SafeEntry[];
    checked: boolean[];
  }

  let groups = $state<DupGroup[]>([]);
  let busyId = $state<string | null>(null);
  let message = $state("");

  function computeGroups(raw: SafeEntry[][]): DupGroup[] {
    return raw
      .map((arr) => ({
        domain: aggregateDomain(arr[0].url),
        username: arr[0].username,
        entries: arr,
        checked: arr.map(() => true),
      }))
      .sort((a, b) => a.domain.localeCompare(b.domain));
  }

  async function reloadGroups() {
    try {
      groups = computeGroups(await api.duplicateGroups());
    } catch { /* 已锁定等失败时保持空 */ }
  }

  onMount(reloadGroups);

  /** 合并目标：勾选条目中「信息最全」的一条（有 TOTP/备注/星标者优先） */
  function score(e: SafeEntry): number {
    let s = 0;
    if (e.has_totp) s += 3;
    if (e.notes) s += 2;
    if (e.favorite) s += 2;
    if (e.title.trim()) s += 1;
    return s;
  }
  function pickBest(list: SafeEntry[]): SafeEntry {
    return list.reduce((a, b) => (score(b) > score(a) ? b : a));
  }

  function targetUrl(domain: string): string {
    return `https://${domain}`;
  }

  async function mergeGroup(g: DupGroup) {
    const toMerge = g.entries.filter((_, i) => g.checked[i]);
    if (toMerge.length < 2) {
      message = "至少勾选两条才能合并";
      return;
    }
    const best = pickBest(toMerge);
    const target = targetUrl(g.domain);
    busyId = g.domain;
    try {
      // V20：更新保留条需要全量字段（含明文密码/TOTP），按需取单条全文；
      // Task 3：生物验证失败走主密码回退确认（仅重试一次）
      const full = await runProtectedAction(GateActions.getEntry, (t) => api.getEntry(best.id, t));
      await api.updateEntry({ ...full, url: target });
      const deleteIds = toMerge.filter((e) => e.id !== best.id).map((e) => e.id);
      if (deleteIds.length > 0) await api.deleteEntries(deleteIds);
      // 服务端重取分组（≥3 条只合并部分时剩余条目会重新成组）
      await reloadGroups();
      message = `已合并 ${toMerge.length} 条 → ${target}`;
      onMerged();
    } finally {
      busyId = null;
    }
  }

  function groupCheckedCount(g: DupGroup): number {
    return g.checked.filter(Boolean).length;
  }
</script>

<div class="modal-backdrop" out:fade={{ duration: prefersReducedMotion.current ? 0 : 150 }}>
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="modal merge-modal" onclick={(e) => e.stopPropagation()}>
    <div class="modal-head">
      <h2>重复项</h2>
      <button class="btn-icon" title="关闭" onclick={onclose}><Icon name="x" size={15} /></button>
    </div>

    <span class="hint">相同「父级域名 + 用户名 + 密码」视为重复。合并后保留信息最全的一条，其余移入垃圾箱，域名归一为父级域名。</span>

    {#if groups.length === 0}
      <div class="empty art-empty">
        <div class="art-orb" aria-hidden="true">
          <Icon name="check" size={40} />
        </div>
        <p class="art-title">没有可合并的重复项</p>
        <p class="art-sub">父级域名、用户名、密码完全相同的条目才会被归为一组</p>
      </div>
    {:else}
      <div class="dup-list">
        {#each groups as g}
          <div class="dup-group">
            <div class="dup-head">
              <div class="dup-meta">
                <span class="dup-domain">{g.domain}</span>
                <span class="dup-user">{g.username || "无用户名"}</span>
              </div>
              <span class="dup-count">{g.entries.length} 条</span>
              <button
                class="btn-primary btn-sm"
                onclick={() => mergeGroup(g)}
                disabled={busyId !== null || groupCheckedCount(g) < 2}
              >
                {busyId === g.domain ? "合并中…" : "合并选中"}
              </button>
            </div>
            <div class="dup-entries">
              {#each g.entries as e, i}
                <label class="dup-item">
                  <input type="checkbox" bind:checked={g.checked[i]} />
                  <span class="dup-title">{e.title || "（无标题）"}</span>
                  <span class="dup-url">{e.url}</span>
                </label>
              {/each}
            </div>
          </div>
        {/each}
      </div>
    {/if}
    {#if message}<div class="error">{message}</div>{/if}

    <div class="row">
      <button class="btn-primary" onclick={onclose}>完成</button>
    </div>
  </div>
</div>
