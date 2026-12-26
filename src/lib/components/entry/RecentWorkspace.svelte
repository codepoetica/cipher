<script lang="ts">
  import { formatRelativeUseTime, selectRecentEntries } from "$lib/recent-entries";
  import { siteMonogram } from "$lib/site-icons";
  import Icon from "$lib/components/common/Icon.svelte";
  import type { SafeEntry } from "$lib/types";

  let {
    entries,
    nowSeconds = Math.floor(Date.now() / 1000),
    onOpenHistory,
    onOpenEntry,
  }: {
    entries: SafeEntry[];
    /** 时钟由父级持有：生产传实时秒级时间戳，测试注入固定值；缺省才回落 Date.now */
    nowSeconds?: number;
    onOpenHistory: () => void;
    onOpenEntry: (entry: SafeEntry) => void;
  } = $props();

  /** 图标回退：无品牌字母简称时用标题首字符；标题为空取域名首字符（与 EntryCard 一致） */
  function initial(entry: SafeEntry): string {
    const t = entry.title.trim();
    if (t) return t.charAt(0);
    try {
      return new URL(entry.url).hostname.charAt(0).toUpperCase();
    } catch {
      return "?";
    }
  }

  // 安全边界：本工作区是安全元数据摘要——只消费标题/用户名/相对使用时间。
  // SafeEntry 本身不含密码明文；组件绝不渲染密码掩码、备注、自定义字段，
  // 除「打开条目」「查看全部」两个入口外不提供任何其他动作按钮。
  const items = $derived.by(() =>
    selectRecentEntries(entries, nowSeconds).map((entry) => ({
      entry,
      icon: siteMonogram(entry.title, entry.url),
      fallback: initial(entry),
      timeLabel: formatRelativeUseTime(entry.last_used_at, nowSeconds),
    })),
  );
</script>

{#if items.length > 0}
  <section class="recent-workspace" aria-label="最近使用">
    <span class="recent-workspace-label"><Icon name="clock" size={12} /> 最近使用</span>
    <span class="recent-workspace-sub" aria-hidden="true">最近 7 天</span>
    <ul class="recent-workspace-list">
      {#each items as item (item.entry.id)}
        <li class="recent-workspace-item">
          <button
            class="recent-workspace-entry"
            aria-label={`打开 ${item.entry.title} 条目`}
            title={item.entry.title}
            onclick={() => onOpenEntry(item.entry)}
          >
            <span class="recent-workspace-icon" aria-hidden="true">{item.icon ?? item.fallback}</span>
            <span class="recent-workspace-name">{item.entry.title}</span>
            {#if item.entry.username}
              <span class="recent-workspace-user">{item.entry.username}</span>
            {/if}
            <span class="recent-workspace-time">{item.timeLabel}</span>
          </button>
        </li>
      {/each}
    </ul>
    <button
      class="recent-workspace-all"
      aria-label="查看全部最近使用"
      onclick={onOpenHistory}
    >全部 →</button>
  </section>
{/if}
