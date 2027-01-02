<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "$lib/api";
  import type { SnapshotBrowseView, SnapshotEntryView, SnapshotMetaView } from "$lib/types";
  import Icon from "$lib/components/common/Icon.svelte";
  import GlyphField from "$lib/components/common/GlyphField.svelte";

  let { onclose }: { onclose: () => void } = $props();

  let snapshots = $state<SnapshotMetaView[]>([]);
  let loading = $state(true);
  let selected = $state<SnapshotMetaView | null>(null);
  let browse = $state<SnapshotBrowseView | null>(null);
  let browsing = $state(false);
  let error = $state("");
  let toast = $state("");
  let creating = $state(false);
  /** 恢复进行中（含冲突检测往返），期间禁用全部恢复按钮防重复提交 */
  let restoring = $state(false);

  /** 三选弹层：当前库已有同 id 条目时，恢复前必须由用户明确选择 替换/存为副本/取消 */
  let conflictTarget = $state<SnapshotEntryView | null>(null);
  let conflictSameUsername = $state(false);

  let toastTimer: ReturnType<typeof setTimeout> | undefined;

  onMount(() => void loadList());

  function msg(e: unknown): string {
    return e instanceof Error ? e.message : String(e);
  }

  async function loadList() {
    loading = true;
    try {
      snapshots = await api.snapshotList();
    } catch (e) {
      error = msg(e);
    }
    loading = false;
  }

  /** 浏览快照：按需解密，展示瘦身条目（纯只读——无复制/显示密码动作，恢复是唯一写操作） */
  async function selectSnapshot(m: SnapshotMetaView) {
    if (!m.readable) return; // 不可读快照（主密码已更换/文件损坏）：灰条不可浏览
    selected = m;
    error = "";
    browsing = true;
    try {
      browse = await api.snapshotBrowse(m.name);
    } catch (e) {
      browse = null;
      error = msg(e);
    }
    browsing = false;
  }

  /** 恢复入口：先冲突检测。无冲突 → 直接以副本模式恢复（不覆盖任何现有条目，无需三选）；
      有冲突 → 三选弹层（替换/存为副本/取消），绝不静默覆盖 */
  async function beginRestore(entry: SnapshotEntryView) {
    if (!selected || restoring) return;
    error = "";
    try {
      const c = await api.snapshotCheckConflict(selected.name, entry.id);
      if (!c.exists) {
        await doRestore(entry, "copy");
        return;
      }
      conflictSameUsername = c.same_username;
      conflictTarget = entry;
    } catch (e) {
      error = msg(e);
    }
  }

  async function doRestore(entry: SnapshotEntryView, mode: "replace" | "copy") {
    if (!selected || restoring) return;
    restoring = true;
    conflictTarget = null;
    try {
      await api.snapshotRestoreEntry(selected.name, entry.id, mode);
      // 恢复的条目保留快照旧 updated_at（会沉在主列表底部）：toast 带条目标题，提示用搜索找回
      toast =
        mode === "replace"
          ? `已用快照版本替换「${entry.title}」；条目保留快照的更新时间，可在主列表搜索该标题找到`
          : `已存为副本「${entry.title}」；可在主列表搜索该标题找到`;
      clearTimeout(toastTimer);
      toastTimer = setTimeout(() => (toast = ""), 6000);
    } catch (e) {
      error = msg(e);
    }
    restoring = false;
  }

  /** 三选弹层开着时吃掉 Escape（捕获监听先于 MainContent 的 window 冒泡监听触发）：
      只关弹层，不连带退出整个时间机器页 */
  function onWindowKeydownCapture(e: KeyboardEvent) {
    if (conflictTarget && e.key === "Escape") {
      e.stopPropagation();
      conflictTarget = null;
    }
  }

  /** 三选弹层确认：doRestore 内部自持守卫，避免模板闭包读可空 state */
  function confirmRestore(mode: "replace" | "copy") {
    if (!conflictTarget) return;
    void doRestore(conflictTarget, mode);
  }

  /** 手动快照：创建后刷新列表，并选中新快照立即浏览 */
  async function createManual() {
    if (creating) return;
    creating = true;
    error = "";
    try {
      const { name } = await api.snapshotCreateManual();
      snapshots = await api.snapshotList();
      const fresh = snapshots.find((s) => s.name === name);
      if (fresh) await selectSnapshot(fresh);
    } catch (e) {
      error = msg(e);
    }
    creating = false;
  }

  // ── 展示辅助 ────────────────────────────────────────────────────────────
  function pad(n: number): string {
    return String(n).padStart(2, "0");
  }
  function fmtTs(ts: number): string {
    if (!ts) return "—";
    const d = new Date(ts * 1000);
    return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
  }
  function fmtDay(ts: number): string {
    const d = new Date(ts * 1000);
    return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
  }
  function fmtSize(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
  }
  function entryLabel(e: SnapshotEntryView): string {
    return e.title || e.username || "（无标题）";
  }
</script>

<svelte:window onkeydowncapture={onWindowKeydownCapture} />

<div class="modal-backdrop">
  <!-- section + aria-label → 隐式 region 角色 -->
  <section class="modal tm-modal" aria-label="时间机器">
    <div class="modal-head">
      <h2>时间机器</h2>
      <div class="tm-head-actions">
        <button class="btn-secondary" disabled={creating} onclick={() => void createManual()}>
          <Icon name="plus" size={13} /> {creating ? "正在创建…" : "立即快照"}
        </button>
        <button class="btn-icon" title="关闭" aria-label="关闭时间机器" onclick={onclose}>
          <Icon name="x" size={15} />
        </button>
      </div>
    </div>

    <div class="tm-body">
      <GlyphField seed={61} />
      <!-- 左：快照列表 -->
      <div class="tm-list">
        {#if loading}
          <p class="tm-hint">正在读取快照列表…</p>
        {:else if snapshots.length === 0}
          <p class="tm-hint">暂无快照。自动快照随每日备份生成，也可点「立即快照」手动创建一份。</p>
        {:else}
          {#each snapshots as m (m.name)}
            <button
              class="snap-row"
              class:active={selected?.name === m.name}
              class:unreadable={!m.readable}
              disabled={!m.readable}
              aria-label={m.readable ? `浏览快照 ${m.name}` : `快照 ${m.name}（不可读）`}
              onclick={() => void selectSnapshot(m)}
            >
              <span class="snap-date">{fmtTs(m.mtime)}</span>
              <span class="snap-meta">
                <span class="snap-badge {m.kind}">{m.kind === "manual" ? "手动" : "自动"}</span>
                <span class="snap-size">{fmtSize(m.size)}</span>
                {#if !m.readable}<span class="snap-unreadable">不可读</span>{/if}
              </span>
            </button>
          {/each}
        {/if}
      </div>

      <!-- 右：快照条目浏览 -->
      <div class="tm-browse">
        {#if !selected}
          <p class="tm-hint">从左侧选择一份快照，查看当时的条目。</p>
        {:else if browsing}
          <p class="tm-hint">正在解密快照…</p>
        {:else if browse}
          <div class="tm-browse-head">
            <span class="tm-browse-date">{browse.date_label}</span>
            <span class="tm-browse-count">{browse.entries.length} 条</span>
          </div>
          {#if browse.entries.length === 0}
            <p class="tm-hint">这份快照没有可见条目。</p>
          {:else}
            <ul class="tm-entries">
              {#each browse.entries as e (e.id)}
                <li class="tm-entry">
                  <div class="tm-entry-main">
                    <span class="tm-entry-title">{entryLabel(e)}</span>
                    {#if e.username}<span class="tm-entry-user">{e.username}</span>{/if}
                  </div>
                  <div class="tm-entry-side">
                    {#if e.category}<span class="tm-entry-cat">{e.category}</span>{/if}
                    <span class="tm-entry-time">{fmtDay(e.updated_at)}</span>
                    <button
                      class="btn-secondary tm-restore"
                      aria-label={`恢复 ${entryLabel(e)}`}
                      disabled={restoring}
                      onclick={() => void beginRestore(e)}
                    >
                      恢复
                    </button>
                  </div>
                </li>
              {/each}
            </ul>
          {/if}
        {/if}
      </div>
    </div>

    {#if error}
      <p class="tm-error" role="alert">{error}</p>
    {/if}
    {#if toast}
      <p class="tm-toast" role="status">{toast}</p>
    {/if}
  </section>
</div>

{#if conflictTarget}
  <div class="tm-confirm" role="dialog" aria-modal="true" aria-label="恢复冲突">
    <div class="tm-confirm-card">
      <p class="tm-confirm-text">
        当前密码库已存在同 ID 条目「{entryLabel(conflictTarget)}」
        {#if conflictSameUsername}（用户名相同）{/if}。请选择恢复方式：
      </p>
      <div class="tm-confirm-actions">
        <button class="btn-danger" disabled={restoring} onclick={() => confirmRestore("replace")}>
          替换现有条目
        </button>
        <button class="btn-secondary" disabled={restoring} onclick={() => confirmRestore("copy")}>
          存为副本
        </button>
        <button class="btn-secondary" onclick={() => (conflictTarget = null)}>取消</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .tm-modal {
    width: min(860px, 94%);
    max-width: 94%;
    min-width: min(560px, 94%);
  }
  .tm-head-actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .tm-head-actions .btn-secondary {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .tm-body {
    display: flex;
    gap: 14px;
    min-height: 320px;
    max-height: 60vh;
  }
  .tm-list {
    width: 264px;
    flex: none;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding-right: 2px;
    border-right: 1px solid var(--border);
  }
  .tm-browse {
    flex: 1;
    overflow-y: auto;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .tm-hint {
    color: var(--text-muted);
    font-size: var(--text-sm);
    line-height: 1.6;
    margin: 8px 2px;
  }
  .snap-row {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
    padding: 9px 11px;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--surface);
    color: inherit;
    cursor: pointer;
    text-align: left;
    font: inherit;
  }
  .snap-row:hover:not(:disabled) {
    border-color: var(--accent-text);
  }
  .snap-row.active {
    border-color: var(--accent-text);
    box-shadow: 0 0 0 1px var(--accent);
  }
  /* 不可读快照：置灰禁用，不可浏览/恢复 */
  .snap-row:disabled {
    cursor: not-allowed;
    opacity: 0.45;
    filter: grayscale(1);
  }
  .snap-date {
    font-size: 13.5px;
    font-weight: 500;
  }
  .snap-meta {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: var(--text-sm);
    color: var(--text-muted);
  }
  .snap-badge {
    font-size: 11px;
    padding: 1px 8px;
    border-radius: 999px;
    border: 1px solid var(--border);
  }
  .snap-badge.manual {
    color: var(--accent-text);
    border-color: var(--accent-text);
  }
  .snap-unreadable {
    color: var(--danger);
  }
  .tm-browse-head {
    display: flex;
    align-items: baseline;
    gap: 10px;
  }
  .tm-browse-date {
    font-size: 15px;
    font-weight: 600;
  }
  .tm-browse-count {
    font-size: var(--text-sm);
    color: var(--text-muted);
  }
  .tm-entries {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .tm-entry {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 8px 11px;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--surface);
  }
  .tm-entry-main {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .tm-entry-title {
    font-size: 13.5px;
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .tm-entry-user {
    font-size: var(--text-sm);
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .tm-entry-side {
    display: flex;
    align-items: center;
    gap: 10px;
    flex: none;
  }
  .tm-entry-cat {
    font-size: 11px;
    color: var(--text-muted);
    border: 1px solid var(--border);
    border-radius: 999px;
    padding: 1px 8px;
  }
  .tm-entry-time {
    font-size: var(--text-sm);
    color: var(--text-muted);
  }
  .tm-restore {
    font-size: var(--text-sm);
    padding: 3px 12px;
  }
  .tm-error {
    margin: 0;
    color: var(--danger);
    font-size: var(--text-sm);
  }
  .tm-toast {
    margin: 0;
    color: var(--success);
    font-size: var(--text-sm);
    line-height: 1.6;
  }
  /* 三选弹层：盖在时间机器页之上（modal-backdrop z-60） */
  .tm-confirm {
    position: fixed;
    inset: 0;
    z-index: 70;
    display: flex;
    align-items: center;
    justify-content: center;
    background: var(--overlay-scrim);
  }
  .tm-confirm-card {
    background: var(--surface-elevated, var(--surface));
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    box-shadow: var(--shadow-lg, 0 12px 40px rgba(0, 0, 0, 0.35));
    padding: 18px 20px;
    width: min(420px, 90%);
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .tm-confirm-text {
    margin: 0;
    font-size: 13.5px;
    line-height: 1.7;
  }
  .tm-confirm-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
  /* 窄屏(iPhone):列表与浏览区纵向堆叠,快照列表限高;条目行允许换行。
     桌面 body.mobile 不存在 → 零影响 */
  :global(body.mobile) .tm-body {
    flex-direction: column;
    max-height: calc(100vh - 200px);
  }
  :global(body.mobile) .tm-list {
    width: 100%;
    flex: none;
    max-height: 176px;
    border-right: none;
    border-bottom: 1px solid var(--border);
    padding-right: 0;
    padding-bottom: 8px;
  }
  :global(body.mobile) .tm-entry {
    flex-wrap: wrap;
  }
  :global(body.mobile) .tm-entry-side {
    flex-wrap: wrap;
  }
</style>
