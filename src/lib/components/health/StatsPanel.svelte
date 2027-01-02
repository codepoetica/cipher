<script lang="ts">
  import Icon from "$lib/components/common/Icon.svelte";
  import type { SafeEntry, HealthReport } from "$lib/types";

  let { entries, health, onclose, onSelectCategory }: {
    entries: SafeEntry[];
    health: HealthReport | null;
    onclose: () => void;
    /** 点击分类条 → 主列表筛选到该分类（"未分类" 传空串） */
    onSelectCategory?: (c: string) => void;
  } = $props();

  const total = $derived(entries.length);
  const favorites = $derived(entries.filter((e) => e.favorite).length);
  const totpCount = $derived(entries.filter((e) => e.has_totp).length);
  const staleCount = $derived(health?.stale.length ?? 0);

  /** 分类分布：按条目数降序，条宽按最大值归一 */
  const catBars = $derived.by(() => {
    const m = new Map<string, number>();
    for (const e of entries) {
      const cs = e.categories.length ? e.categories : ["未分类"];
      for (const c of cs) m.set(c, (m.get(c) ?? 0) + 1);
    }
    const arr = [...m.entries()].map(([label, count]) => ({ label, count }));
    arr.sort((a, b) => b.count - a.count);
    const max = Math.max(1, ...arr.map((x) => x.count));
    return arr.map((x) => ({ ...x, pct: Math.max(4, Math.round((x.count / max) * 100)) }));
  });

  /** 健康概览：状态色固定，配图标+标签，绝不只用颜色 */
  const statuses = $derived.by(() => {
    const h = health;
    return [
      { key: "weak", icon: "alert", label: "弱密码", count: h?.weak.length ?? 0 },
      { key: "reused", icon: "repeat", label: "重复", count: h?.reused.length ?? 0 },
      { key: "similar", icon: "link", label: "相似", count: h?.similar.length ?? 0 },
      { key: "stale", icon: "snow", label: "冷门", count: h?.stale.length ?? 0 },
      { key: "expired", icon: "clock", label: "久未变更", count: h?.expired.length ?? 0 },
      { key: "pwned", icon: "unlock", label: "泄露", count: h?.pwned.length ?? 0 },
    ];
  });

  /** 最近使用的条目 */
  const recent = $derived.by(() =>
    [...entries].filter((e) => e.last_used_at > 0).sort((a, b) => b.last_used_at - a.last_used_at).slice(0, 6)
  );

  function timeAgo(ts: number): string {
    const diff = Date.now() / 1000 - ts;
    if (diff < 60) return "刚刚";
    if (diff < 3600) return `${Math.floor(diff / 60)} 分钟前`;
    if (diff < 86400) return `${Math.floor(diff / 3600)} 小时前`;
    if (diff < 86400 * 30) return `${Math.floor(diff / 86400)} 天前`;
    return new Date(ts * 1000).toLocaleDateString("zh-CN");
  }
</script>

<div class="content-header">
  <div class="head-left">
    <h2>统计</h2>
    <span class="count">{total} 条</span>
  </div>
  <div class="head-right">
    <button class="btn-secondary" onclick={onclose}><Icon name="x" size={14} /> 返回</button>
  </div>
</div>

<div class="content-scroll">
  <div class="stats-grid">
    <div class="stat-tile"><span class="stat-num">{total}</span><span class="stat-label">全部条目</span></div>
    <div class="stat-tile"><span class="stat-num">{favorites}</span><span class="stat-label">星标收藏</span></div>
    <div class="stat-tile"><span class="stat-num">{totpCount}</span><span class="stat-label">两步验证</span></div>
    <div class="stat-tile"><span class="stat-num">{staleCount}</span><span class="stat-label">冷门条目</span></div>
  </div>

  {#if catBars.length > 0}
    <section class="stats-sec">
      <h3 class="stats-title"><Icon name="tag" size={13} /> 分类分布</h3>
      <div class="cat-bars">
        {#each catBars as c}
          <div
            class="cat-bar-row"
            class:clickable={!!onSelectCategory}
            role="button"
            tabindex="0"
            onclick={() => onSelectCategory?.(c.label === "未分类" ? "" : c.label)}
            onkeydown={(e) => { if ((e.key === 'Enter' || e.key === ' ') && onSelectCategory) { e.preventDefault(); onSelectCategory(c.label === "未分类" ? "" : c.label); } }}
          >
            <span class="cat-bar-label" title={c.label}>{c.label}</span>
            <div class="cat-bar-track"><div class="cat-bar-fill" style:width={`${c.pct}%`}></div></div>
            <span class="cat-bar-count">{c.count}</span>
          </div>
        {/each}
      </div>
    </section>
  {/if}

  <section class="stats-sec">
    <h3 class="stats-title"><Icon name="shield" size={13} /> 健康概览</h3>
    <div class="stats-status">
      {#each statuses as s}
        <span class="stats-chip {s.key}"><Icon name={s.icon} size={12} /> {s.label} <b>{s.count}</b></span>
      {/each}
    </div>
  </section>

  {#if recent.length > 0}
    <section class="stats-sec">
      <h3 class="stats-title"><Icon name="clock" size={13} /> 最近使用</h3>
      <div class="recent-list">
        {#each recent as e}
          <div class="recent-item">
            <span class="recent-title">{e.title}</span>
            <span class="recent-meta">{timeAgo(e.last_used_at)}</span>
          </div>
        {/each}
      </div>
    </section>
  {/if}
</div>

<style>
  .stats-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(130px, 1fr));
    gap: 10px;
    margin-bottom: 18px;
  }
  .stat-tile {
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    padding: 14px 16px;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .stat-num {
    font-size: 26px;
    font-weight: 500;
    font-variant-numeric: tabular-nums;
    color: var(--text);
    line-height: 1.1;
  }
  .stat-label {
    font-size: 12px;
    color: var(--text-muted);
    letter-spacing: 0.08em;
  }
  .stats-sec {
    margin-top: 4px;
  }
  .stats-title {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0 0 10px;
    font-size: 13px;
    font-weight: 400;
    font-family: var(--font-seal);
    letter-spacing: var(--title-ls);
    color: var(--text);
  }
  .cat-bars {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .cat-bar-row {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .cat-bar-row.clickable {
    cursor: pointer;
    border-radius: 8px;
    padding: 3px 4px;
    margin: -3px -4px;
    transition: background-color 0.15s ease;
  }
  .cat-bar-row.clickable:hover {
    background: var(--surface-hover);
  }
  .cat-bar-label {
    width: 84px;
    font-size: 13px;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    flex-shrink: 0;
  }
  .cat-bar-track {
    flex: 1;
    height: 12px;
    border-radius: 999px;
    background: var(--surface);
    overflow: hidden;
  }
  .cat-bar-fill {
    height: 100%;
    border-radius: 999px;
    background: linear-gradient(90deg, var(--accent), var(--accent-hover));
  }
  .cat-bar-count {
    width: 34px;
    text-align: right;
    font-size: 13px;
    font-variant-numeric: tabular-nums;
    color: var(--text);
    flex-shrink: 0;
  }
  .stats-status {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .stats-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 6px 12px;
    border-radius: 999px;
    font-size: 13px;
  }
  .stats-chip b {
    font-weight: 600;
  }
  .stats-chip.weak { background: var(--health-weak-soft); color: var(--health-weak); }
  .stats-chip.reused { background: var(--health-reused-soft); color: var(--health-reused); }
  .stats-chip.similar { background: var(--health-similar-soft); color: var(--health-similar); }
  .stats-chip.stale { background: var(--health-stale-soft); color: var(--health-stale); }
  .stats-chip.expired { background: var(--health-expired-soft); color: var(--health-expired); }
  .stats-chip.pwned { background: var(--health-pwned-soft); color: var(--health-pwned); }
  .recent-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .recent-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 9px 12px;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    font-size: 13px;
  }
  .recent-title {
    color: var(--text);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .recent-meta {
    color: var(--text-muted);
    font-size: 12px;
    flex-shrink: 0;
  }
</style>
