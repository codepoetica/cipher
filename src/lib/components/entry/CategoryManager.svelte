<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { api } from "$lib/api";
  import { GateActions, runProtectedAction } from "$lib/components/common/sensitive-action";
  import type { SafeEntry, Settings } from "$lib/types";
  import Icon from "$lib/components/common/Icon.svelte";

  let { settings, entries, onclose, onsaved }: {
    settings: Settings;
    /** 用于显示每个分类下的条目数（仅需分类元数据，SafeEntry 足够） */
    entries: SafeEntry[];
    onclose: () => void;
    /** 保存成功回调（刷新主界面的分类显示） */
    onsaved: () => void;
  } = $props();

  /** 各分类条目数 */
  const counts = $derived.by(() => {
    const m = new Map<string, number>();
    for (const e of entries) for (const c of e.categories) m.set(c, (m.get(c) ?? 0) + 1);
    return m;
  });

  let categories = $state<string[]>(untrack(() => [...settings.categories]));
  let newCategory = $state("");
  let message = $state("");

  // 分类以 get_categories 为准：settings.categories 是前端 prop，新增密码后可能滞后
  onMount(() => {
    void (async () => {
      try {
        categories = await api.getCategories();
      } catch {
        // 兜底：沿用 settings.categories
      }
    })();
  });

  async function persist() {
    // Task 3：settings 落盘可能触发 settings_security 门（降级方向），生物失败回退确认后仅重试一次
    await runProtectedAction(GateActions.settingsSecurity, (t) =>
      api.setSettings({ ...settings, categories }, t));
    onsaved();
  }

  async function addCategory() {
    const c = newCategory.trim();
    if (!c) return;
    if (categories.includes(c)) {
      message = "分类已存在";
      return;
    }
    categories = [...categories, c];
    newCategory = "";
    message = "";
    await persist();
  }

  async function removeCategory(c: string) {
    categories = categories.filter((x) => x !== c);
    message = "";
    await api.removeCategoryRefs(c); // L01：先剥离条目上的分类引用，防分类「复活」
    await persist();
  }

  /** 分类上移/下移（决定侧边栏显示顺序） */
  async function moveCategory(c: string, dir: -1 | 1) {
    const i = categories.indexOf(c);
    const j = i + dir;
    if (i < 0 || j < 0 || j >= categories.length) return;
    const next = [...categories];
    [next[i], next[j]] = [next[j], next[i]];
    categories = next;
    await persist();
  }
</script>

<div class="content-header">
  <div class="head-left">
    <h2>分类管理</h2>
    <span class="count">{categories.length} 个</span>
  </div>
  <div class="head-right">
    <button class="btn-secondary" onclick={onclose}>
      <Icon name="x" size={14} /> 返回
    </button>
  </div>
</div>

<div class="content-scroll">
  <div class="cat-add-row">
    <input bind:value={newCategory} placeholder="新分类名，回车添加" onkeydown={(e) => { if (e.key === "Enter") addCategory(); }} />
    <button class="btn-primary" onclick={addCategory}><Icon name="plus" size={14} /> 新增</button>
  </div>

  {#if categories.length}
    <div class="cat-manage-list">
      {#each categories as c, i}
        <div class="cat-manage-item">
          <span class="cat-idx">{i + 1}</span>
          <span class="cat-name">{c}</span>
          <span class="cat-count">{counts.get(c) ?? 0} 条</span>
          <div class="cat-actions">
            <button class="btn-ghost btn-icon" title="上移" onclick={() => moveCategory(c, -1)} disabled={i === 0}>
              <Icon name="arrow-up" size={14} />
            </button>
            <button class="btn-ghost btn-icon" title="下移" onclick={() => moveCategory(c, 1)} disabled={i === categories.length - 1}>
              <Icon name="arrow-down" size={14} />
            </button>
            <button class="btn-danger btn-icon" title="删除分类" onclick={() => removeCategory(c)}>
              <Icon name="trash" size={14} />
            </button>
          </div>
        </div>
      {/each}
    </div>
    <span class="hint">↑↓ 调整顺序，决定侧边栏分类排列；新建密码时填写分类即可自动创建。</span>
  {:else}
    <div class="empty art-empty">
      <div class="art-orb" aria-hidden="true">
        <Icon name="tag" size={40} />
      </div>
      <p class="art-title">还没有分类</p>
      <p class="art-sub">在上方输入分类名添加，或在新建密码时填写分类自动创建</p>
    </div>
  {/if}
  {#if message}<div class="error">{message}</div>{/if}
</div>
