<!-- 导入预览确认：列表 + 全选 + 确认/取消 -->
<script lang="ts">
  import { api } from "$lib/api";
  import Icon from "$lib/components/common/Icon.svelte";
  import type { ImportPreview } from "$lib/types";

  let { onclose, onImported }: {
    onclose: () => void;
    onImported: (n: number) => void;
  } = $props();

  let preview = $state<ImportPreview | null>(null);
  let selected = $state<Set<number>>(new Set());
  let busy = $state(false);
  let error = $state("");

  async function load() {
    try {
      preview = await api.importParseFile();
      selected = new Set(preview.rows.map((_, i) => i));
    } catch (e) {
      error = String(e);
      preview = null;
    }
  }
  void load();

  function toggle(i: number) {
    const next = new Set(selected);
    if (next.has(i)) next.delete(i); else next.add(i);
    selected = next;
  }
  function toggleAll() {
    if (!preview) return;
    selected = selected.size === preview.rows.length
      ? new Set()
      : new Set(preview.rows.map((_, i) => i));
  }

  async function confirm() {
    if (!preview || selected.size === 0) return;
    busy = true;
    error = "";
    try {
      const n = await api.importConfirm([...selected]);
      onImported(n);
    } catch (e) {
      error = String(e);
      busy = false;
    }
  }
</script>

{#if preview}
  <div class="modal-backdrop">
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="modal import-modal" onclick={(e) => e.stopPropagation()}>
      <div class="modal-head">
        <h2>导入预览（{preview.total} 条）</h2>
        <button class="btn-icon" title="关闭" onclick={onclose}><Icon name="x" size={15} /></button>
      </div>
      <div class="import-toolbar">
        <label class="check-row">
          <input type="checkbox" checked={preview.rows.length > 0 && selected.size === preview.rows.length} onclick={toggleAll} />
          <span class="check-text"><span class="check-title">全选</span></span>
        </label>
        <span class="hint">已选 {selected.size} / {preview.rows.length}</span>
      </div>
      <div class="import-list">
        {#each preview.rows as row, i}
          <label class="import-row">
            <input type="checkbox" checked={selected.has(i)} onclick={() => toggle(i)} />
            <span class="import-main">
              <span class="import-title">{row.title || "(无标题)"}</span>
              <span class="import-sub">{row.username}{row.url ? ` · ${row.url}` : ""}{row.category ? ` · ${row.category}` : ""}</span>
            </span>
          </label>
        {/each}
      </div>
      {#if error}<div class="error-badge"><Icon name="alert" size={12} /><span>{error}</span></div>{/if}
      <div class="row import-foot">
        <button class="btn-primary" onclick={confirm} disabled={busy || selected.size === 0}>导入 {selected.size > 0 ? `(${selected.size})` : ""}</button>
        <button class="btn-secondary" onclick={onclose}>取消</button>
      </div>
    </div>
  </div>
{:else if error}
  <div class="modal-backdrop">
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="modal" onclick={(e) => e.stopPropagation()}>
      <div class="modal-head">
        <h2>导入失败</h2>
        <button class="btn-icon" title="关闭" onclick={onclose}><Icon name="x" size={15} /></button>
      </div>
      <p class="hint">{error}</p>
      <div class="row"><button class="btn-primary" onclick={onclose}>关闭</button></div>
    </div>
  </div>
{/if}
