<script lang="ts">
  import { onMount } from "svelte";
  import Icon from "$lib/components/common/Icon.svelte";
  // 快捷键提示文案（与 GeneralPanel 同款判定）
  const mod = /Mac/i.test(navigator.platform) ? "⌘" : "Ctrl";
  import { HEALTH_WORDS, formatSearchToken, removeSearchToken, searchTokens, type SearchToken } from "$lib/search-syntax";
  import { ENTRY_TEMPLATES } from "$lib/entry-templates";
  import type { HealthReport } from "$lib/types";

  type HealthFilter = "weak" | "reused" | "expired" | "similar" | "stale" | "pwned" | "http" | null;

  let {
    query = $bindable(""),
    sortBy = $bindable<"default" | "name" | "used" | "updated" | "created">("default"),
    healthFilter = $bindable<HealthFilter>(null),
    typeFilter = $bindable<string | null>(null),
    category = $bindable("全部"),
    favoriteOnly = $bindable(false),
    keyOnly = $bindable(false),
    searchInput = $bindable<HTMLInputElement | undefined>(undefined),
    health = null as HealthReport | null,
    typeCounts = {} as Record<string, number>,
    keyCount = 0,
    sortedCategories = [] as string[],
    hasEntries = true,
    viewModalsOpen = false,
    onSearchInput,
    onSearchEnter,
    onClearAll,
  }: {
    query?: string;
    sortBy?: "default" | "name" | "used" | "updated" | "created";
    healthFilter?: HealthFilter;
    typeFilter?: string | null;
    category?: string;
    favoriteOnly?: boolean;
    keyOnly?: boolean;
    searchInput?: HTMLInputElement | undefined;
    health?: HealthReport | null;
    typeCounts?: Record<string, number>;
    keyCount?: number;
    sortedCategories?: string[];
    hasEntries?: boolean;
    viewModalsOpen?: boolean;
    onSearchInput: (value: string) => void;
    onSearchEnter: () => void;
    onClearAll: () => void;
  } = $props();

  let rootEl = $state<HTMLDivElement | undefined>(undefined);
  let searchFocused = $state(false);
  let drawerOpen = $state(false);
  let syntaxOpen = $state(false);
  let catsExpanded = $state(false);

  const searchTokenList = $derived(searchTokens(query));
  /** 激活筛选数:category 仅在 ≠「全部」时计入 */
  const activeFilterCount = $derived(
    (healthFilter ? 1 : 0) + (typeFilter ? 1 : 0) + (category !== "全部" ? 1 : 0) + (favoriteOnly ? 1 : 0) + (keyOnly ? 1 : 0)
  );
  /** 条件回显:筛选状态 → 中文 label(与抽屉 chip 文案一致) */
  const activeConds = $derived.by(() => {
    const out: { key: string; label: string; clear: () => void }[] = [];
    const H: Record<string, string> = { weak: "弱密码", reused: "重复", similar: "相似", expired: "久未变更", stale: "冷门", pwned: "HIBP", http: "HTTP" };
    if (healthFilter) out.push({ key: `h:${healthFilter}`, label: H[healthFilter], clear: () => (healthFilter = null) });
    if (typeFilter) {
      const tpl = ENTRY_TEMPLATES.find((t) => t.type === typeFilter);
      out.push({ key: `t:${typeFilter}`, label: tpl?.label ?? typeFilter, clear: () => (typeFilter = null) });
    }
    if (category !== "全部") out.push({ key: `c:${category}`, label: category, clear: () => (category = "全部") });
    if (favoriteOnly) out.push({ key: "fav", label: "仅星标", clear: () => (favoriteOnly = false) });
    if (keyOnly) out.push({ key: "key", label: "密钥", clear: () => (keyOnly = false) });
    return out;
  });

  function setInput(v: string) {
    query = v;
    onSearchInput(v);
  }
  /** 点击语法建议:受支持记号追加进查询(已在则忽略)——自 MainContent 原样迁入 */
  function insertSyntaxToken(word: string) {
    const cur = query.trim();
    if (cur.toLowerCase().split(/\s+/).filter(Boolean).includes(word.toLowerCase())) return;
    setInput(cur ? `${cur} ${word}` : word);
  }
  /** 移除单个记号:重写查询串,保留自由文本与其它记号——原样迁入 */
  function removeQueryToken(t: SearchToken) {
    const next = removeSearchToken(query, t);
    if (next === query) return;
    setInput(next);
  }
  /** Escape 层级:popover → drawer → 让位(viewModalsOpen 时完全不拦截)。
   *  两层都 stopImmediatePropagation:本监听与 MainContent 的 Escape 监听同挂在 window
   *  (子组件 onMount 先 flush、本监听先注册先触发),stopPropagation 拦不住同一
   *  EventTarget 上的后注册监听——必须 stopImmediatePropagation 才能一次 Escape 只关
   *  一层(关抽屉不顺带退回 vault 视图),注册顺序论证与 MainContent.svelte 的
   *  「先关最内层」分层一致 */
  function onWindowKeydown(e: KeyboardEvent) {
    if (e.key !== "Escape" || viewModalsOpen) return;
    if (syntaxOpen) { syntaxOpen = false; e.stopImmediatePropagation(); return; }
    if (drawerOpen) { drawerOpen = false; e.stopImmediatePropagation(); }
  }
  /** 点外关闭抽屉:目标在搜索区内(含筛选按钮、chips)则不关;不 stopPropagation,外点仍可触达其它控件 */
  function onWindowPointerdown(e: PointerEvent) {
    if (!drawerOpen) return;
    if (rootEl && e.target instanceof Node && rootEl.contains(e.target)) return;
    drawerOpen = false;
  }
  onMount(() => {
    window.addEventListener("keydown", onWindowKeydown);
    window.addEventListener("pointerdown", onWindowPointerdown);
    return () => {
      window.removeEventListener("keydown", onWindowKeydown);
      window.removeEventListener("pointerdown", onWindowPointerdown);
    };
  });
</script>

<div class="search-anchor" bind:this={rootEl}>
  <div class="search-row" class:drawer-open={drawerOpen}>
    {#if searchTokenList.length > 0 || activeConds.length > 0}
      <div class="search-conds" role="group" aria-label="当前生效条件">
        {#each searchTokenList as t (formatSearchToken(t))}
          <button type="button" class="token-chip" onmousedown={(e) => e.preventDefault()}
            onclick={() => removeQueryToken(t)} title={`移除条件 ${formatSearchToken(t)}`} aria-label={`移除条件 ${formatSearchToken(t)}`}>
            {formatSearchToken(t)}<Icon name="x" size={11} />
          </button>
        {/each}
        {#each activeConds as c (c.key)}
          <button type="button" class="token-chip cond-chip" onmousedown={(e) => e.preventDefault()}
            title={`移除筛选 ${c.label}`} aria-label={`移除筛选 ${c.label}`} onclick={c.clear}>
            {c.label}<Icon name="x" size={11} />
          </button>
        {/each}
        <button type="button" class="cond-clear" aria-label="清除全部筛选" onclick={onClearAll}>清除全部</button>
      </div>
    {/if}
    <div class="search-box">
      <span class="icon"><Icon name="search" size={15} /></span>
      <input
        bind:value={query}
        bind:this={searchInput}
        aria-label="搜索密码"
        placeholder="搜索标题、用户名、网址… 支持拼音"
        oninput={(e) => onSearchInput((e.currentTarget as HTMLInputElement).value)}
        onkeydown={(e) => { if (e.key === "Enter") { e.preventDefault(); onSearchEnter(); } }}
        onfocus={() => (searchFocused = true)}
        onblur={() => (searchFocused = false)}
      />
      <span class="search-kbd" aria-hidden="true"><kbd>{mod}</kbd>F</span>
    </div>
    <button type="button" class="syntax-help" aria-label="搜索语法速查" title="搜索语法速查" onclick={() => (syntaxOpen = !syntaxOpen)}>
      <span class="syntax-dot">?</span>
    </button>
    <select class="sort-select" bind:value={sortBy} title="排序">
      <option value="default">默认排序</option>
      <option value="name">按名称</option>
      <option value="used">最近使用</option>
      <option value="updated">最近更新</option>
      <option value="created">创建时间</option>
    </select>
    {#if hasEntries}
      <button type="button" class="filter-btn" aria-label="筛选" aria-expanded={drawerOpen} class:open={drawerOpen} onclick={() => (drawerOpen = !drawerOpen)}>
        筛选
        <Icon name={drawerOpen ? "chevron-down" : "chevron-right"} size={13} />
        {#if activeFilterCount > 0}<span class="filter-badge">{activeFilterCount}</span>{/if}
      </button>
    {/if}
  </div>

  {#if drawerOpen && hasEntries}
    <div class="filter-drawer">
      {#if health}
        <div class="filter-row" role="group" aria-label="健康">
          <span class="filter-group-label">健康</span>
          <div class="filter-chips">
            <button class="chip" class:active={healthFilter === null} onclick={() => (healthFilter = null)}>全部</button>
            <button class="chip chip-h weak" class:active={healthFilter === "weak"} onclick={() => { healthFilter = healthFilter === "weak" ? null : "weak"; }}>
              弱密码 <span class="chip-count">{health.weak.length}</span>
            </button>
            <button class="chip chip-h reused" class:active={healthFilter === "reused"} onclick={() => { healthFilter = healthFilter === "reused" ? null : "reused"; }}>
              重复 <span class="chip-count">{health.reused.length}</span>
            </button>
            <button class="chip chip-h similar" class:active={healthFilter === "similar"} onclick={() => { healthFilter = healthFilter === "similar" ? null : "similar"; }}>
              相似 <span class="chip-count">{health.similar.length}</span>
            </button>
            <button class="chip chip-h expired" class:active={healthFilter === "expired"} onclick={() => { healthFilter = healthFilter === "expired" ? null : "expired"; }}>
              久未变更 <span class="chip-count">{health.expired.length}</span>
            </button>
            <button class="chip chip-h stale" class:active={healthFilter === "stale"} onclick={() => { healthFilter = healthFilter === "stale" ? null : "stale"; }}>
              冷门 <span class="chip-count">{health.stale.length}</span>
            </button>
            {#if health.pwned.length > 0}
              <button class="chip chip-h pwned" class:active={healthFilter === "pwned"} onclick={() => { healthFilter = healthFilter === "pwned" ? null : "pwned"; }}>
                HIBP <span class="chip-count">{health.pwned.length}</span>
              </button>
            {/if}
            {#if health.insecure_http.length > 0}
              <button class="chip chip-h http" class:active={healthFilter === "http"} onclick={() => { healthFilter = healthFilter === "http" ? null : "http"; }}>
                HTTP <span class="chip-count">{health.insecure_http.length}</span>
              </button>
            {/if}
          </div>
        </div>
      {/if}
      <div class="filter-row" role="group" aria-label="类型">
        <span class="filter-group-label">类型</span>
        <div class="filter-chips">
          {#each ENTRY_TEMPLATES as tpl (tpl.type)}
            <button class="chip" class:active={typeFilter === tpl.type} onclick={() => (typeFilter = typeFilter === tpl.type ? null : tpl.type)}>
              {tpl.label} <span class="chip-count">{typeCounts[tpl.type] ?? 0}</span>
            </button>
          {/each}
          {#if keyCount > 0 || keyOnly}
            <button class="chip" class:active={keyOnly} onclick={() => (keyOnly = !keyOnly)}>密钥 <span class="chip-count">{keyCount}</span></button>
          {/if}
        </div>
      </div>
      <div class="filter-row" role="group" aria-label="分类">
        <span class="filter-group-label">分类</span>
        <div class="filter-chips">
          <button class="chip" class:active={category === "全部"} onclick={() => (category = "全部")}>全部</button>
          {#each (catsExpanded ? sortedCategories : sortedCategories.slice(0, 6)) as c}
            <button class="chip" class:active={category === c} onclick={() => (category = category === c ? "全部" : c)}>{c}</button>
          {/each}
          {#if sortedCategories.length > 6}
            <button class="chip chip-more" class:active={catsExpanded} onclick={() => (catsExpanded = !catsExpanded)}>
              {catsExpanded ? "收起" : `+${sortedCategories.length - 6}`}
            </button>
          {/if}
          <button class="chip chip-icon" class:active={favoriteOnly} onclick={() => (favoriteOnly = !favoriteOnly)} title="仅星标">
            <Icon name={favoriteOnly ? "star-filled" : "star"} size={13} /> {favoriteOnly ? "星标" : "仅星标"}
          </button>
        </div>
      </div>
    </div>
  {/if}

  {#if searchFocused && !syntaxOpen}
    <div class="search-hint">
      按 标题 / 用户名 / 网址 / 备注 / 自定义字段 搜索 · 支持拼音(gonghang → 工商银行)与模糊匹配 ·
      {#each sortedCategories.slice(0, 6) as c}
        <button type="button" class="syntax-btn" onmousedown={(e) => e.preventDefault()} onclick={() => insertSyntaxToken(`category:${c}`)}>category:{c}</button>
      {/each}
      <button type="button" class="syntax-btn" onmousedown={(e) => e.preventDefault()} onclick={() => insertSyntaxToken("favorite:true")}>favorite:true</button>
      {#each HEALTH_WORDS as w}
        <button type="button" class="syntax-btn" onmousedown={(e) => e.preventDefault()} onclick={() => insertSyntaxToken(w)}>{w}</button>
      {/each}
      <button type="button" class="syntax-btn" aria-label="更多语法" onclick={() => (syntaxOpen = true)}>更多语法 ›</button>
    </div>
  {/if}

  {#if syntaxOpen}
    <div class="syntax-pop">
      <button type="button" class="btn-icon syntax-pop-close" title="关闭" aria-label="关闭速查" onclick={() => (syntaxOpen = false)}><Icon name="x" size={13} /></button>
      <div class="syntax-sec">
        <b>字段过滤</b> · 点选插入
        <div class="syntax-sec-row">
          {#each sortedCategories.slice(0, 4) as c}
            <button type="button" class="syntax-btn" onmousedown={(e) => e.preventDefault()} onclick={() => insertSyntaxToken(`category:${c}`)}>category:{c}</button>
          {/each}
          <button type="button" class="syntax-btn" onmousedown={(e) => e.preventDefault()} onclick={() => insertSyntaxToken("favorite:true")}>favorite:true</button>
        </div>
      </div>
      <div class="syntax-sec">
        <b>健康过滤</b>
        <div class="syntax-sec-row">
          {#each HEALTH_WORDS as w}
            <button type="button" class="syntax-btn" onmousedown={(e) => e.preventDefault()} onclick={() => insertSyntaxToken(w)}>{w}</button>
          {/each}
        </div>
      </div>
      <div class="syntax-sec"><b>技巧</b> · 多词 = AND · 拼音 gonghang = 工商银行 · 模糊匹配自动开启</div>
    </div>
  {/if}
</div>
