<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "$lib/api";
  import type { AuditEntryView } from "$lib/types";

  /** 每页拉取行数：返回 < limit 即该类别耗尽（后端每页都是满额匹配行，游标恒可推进） */
  const PAGE_SIZE = 50;

  /** 类别筛选：value 与后端 action_category 输出一致（类别判定全在服务端，前端不自判） */
  const CATEGORY_FILTERS: { value: string; label: string }[] = [
    { value: "", label: "全部" },
    { value: "session", label: "会话" },
    { value: "export", label: "导出" },
    { value: "gate", label: "门控" },
    { value: "failed", label: "失败" },
  ];

  /** 动作中文映射：未知 action 显示原文（新动作落库后未更新映射也不会出现空白） */
  const ACTION_LABELS: Record<string, string> = {
    unlock: "解锁",
    unlock_failed: "解锁失败",
    lock: "锁定",
    create_vault: "创建保险库",
    change_master_password: "修改主密码",
    /** 后端按 `动作_failed` 动态拼名（改密失败等），自然落 failed 类 */
    change_master_password_failed: "修改主密码失败",
    export_csv: "导出 CSV",
    export_json: "导出 JSON 备份",
    export_html: "导出 HTML 只读版",
    export_encrypted: "导出加密备份",
    settings_security_downgrade: "关闭安全防护",
    clipboard_protect_off: "关闭剪贴板保护",
    remove_category: "删除分类",
    sensitive_fallback_authorized: "回退授权签发",
    sensitive_fallback_used: "回退授权使用",
    export_key_secret: "导出私钥",
    key_remove: "移除密钥材料",
    snapshot_restore: "恢复快照条目",
    sync_cert_trusted: "信任 NAS 证书",
  };

  function actionLabel(action: string): string {
    return ACTION_LABELS[action] ?? action;
  }

  /** 「MM-DD HH:mm」本地时区展示（审计 ts 为 Unix 秒） */
  function formatTime(ts: number): string {
    const d = new Date(ts * 1000);
    const p = (n: number) => String(n).padStart(2, "0");
    return `${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`;
  }

  let category = $state("");
  let entries = $state<AuditEntryView[]>([]);
  let loading = $state(false);
  let error = $state("");
  /** 最近一页是否未满额：true = 该类别已耗尽，隐藏「加载更多」 */
  let exhausted = $state(false);
  /** 在途请求序号：后端同步全量读轮转文件，慢响应会乱序回来，仅最新请求可写状态 */
  let requestSeq = 0;

  /** 拉取一页：beforeTs 为 null 即首页（清空重取），否则以末条 ts 追加（严格小于语义） */
  async function fetchPage(beforeTs: number | null): Promise<void> {
    const seq = ++requestSeq;
    const wanted = category; // 发起前快照：响应回来时类别可能已被切走
    loading = true;
    error = "";
    try {
      const rows = await api.auditTimeline(wanted || null, PAGE_SIZE, beforeTs);
      if (seq !== requestSeq) return; // 过期响应（切类别/新分页已 supersede）：整体丢弃
      entries = beforeTs === null ? rows : [...entries, ...rows];
      exhausted = rows.length < PAGE_SIZE;
    } catch (e) {
      if (seq !== requestSeq) return;
      // 失败不动已加载列表，错误单独展示（见模板），可重试
      error = String(e);
    } finally {
      if (seq === requestSeq) loading = false; // 过期响应不抢最新请求的 loading
    }
  }

  /** 切类别：清空现有行后按新类别服务端重拉（首页，不带游标） */
  function selectCategory(value: string): void {
    if (category === value) return;
    category = value;
    entries = [];
    exhausted = false;
    void fetchPage(null);
  }

  /** 加载更多：以本页最后一条 ts 作 before_ts 游标追加 */
  function loadMore(): void {
    const last = entries[entries.length - 1];
    if (!last || loading) return;
    void fetchPage(last.ts);
  }

  onMount(() => {
    void fetchPage(null);
  });
</script>

<section class="audit-panel" aria-labelledby="audit-heading">
  <div class="set-title" id="audit-heading">审计日志</div>

  <div class="audit-chips" role="group" aria-label="类别筛选">
    {#each CATEGORY_FILTERS as f}
      <button
        type="button"
        class="chip"
        class:active={category === f.value}
        aria-pressed={category === f.value}
        onclick={() => selectCategory(f.value)}
      >{f.label}</button>
    {/each}
  </div>

  {#if error}
    <!-- 错误单独展示：不替换已加载列表（分页失败时可重试，行不丢） -->
    <p class="audit-error" role="alert">{error}</p>
  {/if}

  {#if entries.length === 0 && !loading && !error}
    <p class="audit-empty">暂无审计记录</p>
  {:else if entries.length > 0}
    <ul class="audit-list">
      {#each entries as e}
        <li class="audit-row" class:audit-failed={e.category === "failed"}>
          <span class="audit-time">{formatTime(e.ts)}</span>
          <span class="audit-action">{actionLabel(e.action)}</span>
          {#if e.detail}<span class="audit-detail">{e.detail}</span>{/if}
        </li>
      {/each}
    </ul>
    {#if !exhausted}
      <button type="button" class="btn-secondary audit-more" disabled={loading} onclick={loadMore}>
        {loading ? "加载中…" : "加载更多"}
      </button>
    {/if}
  {/if}
</section>

<style>
  .audit-chips {
    display: flex;
    gap: 5px;
    flex-wrap: wrap;
  }
  .audit-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
    max-height: 320px;
    overflow-y: auto;
  }
  /* 照 .banner/.trash-item 既有风格：surface 底 + 边框胶囊行；行内「·」分隔段（时间 · 动作 · 详情） */
  .audit-row {
    display: flex;
    align-items: baseline;
    gap: 8px;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    padding: 7px 12px;
    font-size: 12.5px;
    color: var(--text-secondary);
    word-break: break-all;
  }
  .audit-action::before {
    content: "·";
    color: var(--text-muted);
    margin-right: 8px;
  }
  .audit-detail::before {
    content: "·";
    color: var(--text-muted);
    margin-right: 8px;
  }
  .audit-time {
    color: var(--text-muted);
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: 12px;
    flex-shrink: 0;
  }
  .audit-action {
    color: var(--text);
    flex-shrink: 0;
  }
  .audit-detail {
    color: var(--text-secondary);
    min-width: 0;
  }
  /* failed 类整行红色高亮（danger 软底 + danger 字色，与 .error-badge 同族） */
  .audit-row.audit-failed {
    background: var(--danger-soft);
    border-color: color-mix(in srgb, var(--danger) 28%, transparent);
  }
  .audit-failed .audit-action,
  .audit-failed .audit-detail {
    color: var(--danger);
  }
  .audit-more {
    align-self: flex-start;
  }
  .audit-empty {
    font-size: 12.5px;
    color: var(--text-muted);
    margin: 0;
  }
  .audit-error {
    font-size: 12.5px;
    color: var(--danger);
    margin: 0;
  }
  /* 窄屏(iPhone):时间/动作/详情三段允许换行成卡片式堆叠,避免溢出 */
  :global(body.mobile) .audit-row {
    flex-wrap: wrap;
  }
</style>
