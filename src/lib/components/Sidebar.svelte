<!-- src/lib/components/Sidebar.svelte -->
<script lang="ts">
  import Icon from "$lib/components/common/Icon.svelte";
  import Logo from "$lib/components/common/Logo.svelte";

  let {
    activeId = "vault",
    open = false,
    checking = false,
    themeIcon = "moon",
    counts = { health: 0, reused: 0, dupCards: 0, trash: 0 },
    onNav,
    onClose,
  }: {
    activeId?: string;
    open?: boolean;
    checking?: boolean;
    themeIcon?: "moon" | "sun";
    counts?: { health: number; reused: number; dupCards: number; trash: number };
    onNav: (id: string) => void;
    onClose: () => void;
  } = $props();

  /** 「安全工具」折叠状态:localStorage 记忆,隐私模式等异常下静默降级为不记忆 */
  const TOOLS_KEY = "cipher.sidebar.toolsExpanded";
  let toolsExpanded = $state(readTools());

  function readTools(): boolean {
    try {
      return localStorage.getItem(TOOLS_KEY) === "1";
    } catch {
      return false;
    }
  }
  function toggleTools() {
    toolsExpanded = !toolsExpanded;
    try {
      localStorage.setItem(TOOLS_KEY, toolsExpanded ? "1" : "0");
    } catch { /* 不可写:仅影响下次默认折叠 */ }
  }
  /** 导航统一出口:先关移动抽屉再上抛 */
  function nav(id: string) {
    onClose();
    onNav(id);
  }
</script>

<aside class="sidebar" class:open={open}>
  <!-- 移动端抽屉专用:点遮罩关闭已禁用,补显式关闭按钮(桌面端 CSS 隐藏) -->
  <button type="button" class="drawer-close" title="关闭导航" aria-label="关闭导航" onclick={onClose}>
    <Icon name="x" size={16} />
  </button>
  <!-- 品牌锚点：印章 + 「密语」渐变字标，纯展示不可点（aria-hidden） -->
  <div class="sidebar-brand" aria-hidden="true">
    <Logo size={24} showWord={false} />
    <span class="brand-cn">密语</span>
  </div>
  <div class="nav-scroll">
  <div class="nav-label">保险库</div>
  <button class="nav-btn" class:active={activeId === "vault"} aria-current={activeId === "vault" ? "page" : undefined} onclick={() => nav("vault")}>
    <Icon name="key" size={15} /> 我的密码
  </button>
  <button class="nav-btn" class:active={activeId === "recent"} aria-current={activeId === "recent" ? "page" : undefined} onclick={() => nav("recent")}>
    <Icon name="clock" size={15} /> 最近使用
  </button>
  <button class="nav-btn" class:active={activeId === "timemachine"} aria-current={activeId === "timemachine" ? "page" : undefined} onclick={() => nav("timemachine")}>
    <Icon name="rotate-ccw" size={15} /> 时间机器
  </button>
  <div class="nav-label">健康</div>
  <button class="nav-btn" class:active={activeId === "health"} aria-current={activeId === "health" ? "page" : undefined} onclick={() => nav("health")}>
    <Icon name="shield" size={15} /> 健康报告
    {#if checking}
      <span class="nav-count" title="泄露检测中">…</span>
    {:else if counts.health > 0}
      <span class="nav-count">{counts.health}</span>
    {/if}
  </button>
  <div class="nav-label">更多</div>
  <button class="nav-btn" class:active={activeId === "trash"} aria-current={activeId === "trash" ? "page" : undefined} onclick={() => nav("trash")}>
    <Icon name="archive" size={15} /> 垃圾箱
    {#if counts.trash > 0}<span class="nav-count">{counts.trash}</span>{/if}
  </button>

  <button class="nav-btn nav-group-toggle" aria-expanded={toolsExpanded} onclick={toggleTools}>
    <Icon name={toolsExpanded ? "chevron-down" : "chevron-right"} size={13} /> 安全工具
  </button>
  {#if toolsExpanded}
    <button class="nav-btn nav-sub" class:active={activeId === "reused"} aria-current={activeId === "reused" ? "page" : undefined} onclick={() => nav("reused")}>
      <Icon name="key" size={15} /> 重复密码
      {#if counts.reused > 0}<span class="nav-count">{counts.reused}</span>{/if}
    </button>
    <button class="nav-btn nav-sub" class:active={activeId === "dupCards"} aria-current={activeId === "dupCards" ? "page" : undefined} onclick={() => nav("dupCards")}>
      <Icon name="copy" size={15} /> 重复卡片
      {#if counts.dupCards > 0}<span class="nav-count">{counts.dupCards}</span>{/if}
    </button>
    <button class="nav-btn nav-sub" class:active={activeId === "stats"} aria-current={activeId === "stats" ? "page" : undefined} onclick={() => nav("stats")}>
      <Icon name="chart" size={15} /> 统计
    </button>
  {/if}

  </div>
  <div class="foot-row">
    <button class="foot-btn" title="分类管理" aria-label="分类管理" onclick={() => nav("categories")}><Icon name="tag" size={15} /></button>
    <button class="foot-btn" title="切换主题" aria-label="切换主题" onclick={() => nav("theme")}><Icon name={themeIcon} size={15} /></button>
    <button class="foot-btn" title="设置" aria-label="设置" onclick={() => nav("settings")}><Icon name="settings" size={15} /></button>
    <button class="foot-btn" title="帮助" aria-label="帮助" onclick={() => nav("help")}><Icon name="help-circle" size={15} /></button>
  </div>
  <button class="lock-btn" onclick={() => nav("lock")}>
    <Icon name="lock" size={15} /> 锁定
  </button>
</aside>
