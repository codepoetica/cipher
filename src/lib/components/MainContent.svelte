<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { get } from "svelte/store";
  import { prefersReducedMotion } from "svelte/motion";
  import { fade } from "svelte/transition";
  import { createVirtualizer } from "@tanstack/svelte-virtual";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { api } from "$lib/api";
  import { parseSearchQuery } from "$lib/search-syntax";
  import { type EntryHit } from "$lib/entry-match";
  import { createIncrementSignalGate } from "$lib/increment-signal";
  import type { Entry, SafeEntry, HealthReport, Settings, PhishFinding, View } from "$lib/types";
  import { PHISH_KIND_TEXT } from "$lib/types";
  import Icon from "$lib/components/common/Icon.svelte";
  import GlyphField from "$lib/components/common/GlyphField.svelte";
  import { GateActions, isGatePending, runProtectedAction } from "$lib/components/common/sensitive-action";
  import { siteMonogram } from "$lib/site-icons";
  import { ENTRY_TEMPLATES } from "$lib/entry-templates";
  import EntryCard from "$lib/components/entry/EntryCard.svelte";
  import VaultToolbar from "$lib/components/entry/VaultToolbar.svelte";
  import RecentWorkspace from "$lib/components/entry/RecentWorkspace.svelte";
  import EntryForm from "$lib/components/entry/EntryForm.svelte";
  import PasswordGenerator from "$lib/components/settings/PasswordGenerator.svelte";
  import CategoryManager from "$lib/components/entry/CategoryManager.svelte";
  import StatsPanel from "$lib/components/health/StatsPanel.svelte";
  import ConfirmModal from "$lib/components/common/ConfirmModal.svelte";
  import EntryDetail from "$lib/components/entry/EntryDetail.svelte";
  import ReusedPasswords from "$lib/components/health/ReusedPasswords.svelte";
  import StaticQR from "$lib/components/qr/StaticQR.svelte";
  import { buildOtpauthUri } from "$lib/otpauth";

  let {
    settings,
    entries,
    reusedEntries,
    health,
    trash,
    categories,
    sortedCategories,
    viewModalsOpen,
    breachSkipped,
    backupBanner = $bindable(false),
    query = $bindable(""),
    category = $bindable("全部"),
    healthFilter = $bindable<"weak" | "reused" | "expired" | "similar" | "stale" | "pwned" | "http" | null>(null),
    view = $bindable<View>("vault"),
    onrefresh,
    onSearchInput,
    onSettingsUpdated,
    onOpenSettings,
    onOpenHelp,
    onLock,
    onViewEscape,
    openGeneratorFrom = 0,
    hitMap = new Map<string, EntryHit>(),
    quickGeneratePassword = $bindable(null),
  }: {
    settings: Settings;
    entries: SafeEntry[];
    reusedEntries: SafeEntry[];
    health: HealthReport | null;
    trash: SafeEntry[];
    categories: string[];
    sortedCategories: string[];
    viewModalsOpen: boolean;
    breachSkipped: number;
    backupBanner: boolean;
    query: string;
    category: string;
    healthFilter: "weak" | "reused" | "expired" | "similar" | "stale" | "pwned" | "http" | null;
    view: View;
    onrefresh: () => Promise<SafeEntry[]>;
    onSearchInput: (value: string) => void;
    onSettingsUpdated: () => void;
    onOpenSettings: () => void;
    onOpenHelp: () => void;
    onLock: () => void;
    onViewEscape: () => void;
    openGeneratorFrom?: number;
    hitMap?: Map<string, EntryHit>;
    quickGeneratePassword?: string | null;
  } = $props();

  /** 数据刷新：委托给 MainView（数据层归属父组件），返回最新条目供局部联动 */
  function refresh(): Promise<SafeEntry[]> {
    return onrefresh();
  }

  let sortBy = $state<"default" | "name" | "used" | "updated" | "created">("default");
  let favoriteOnly = $state(false);
  /** 类型筛选（密钥柜 Task 2）：「密钥」= entry.key 存在（密钥是条目附加材料而非 entry_type） */
  let keyOnly = $state(false);
  const keyCount = $derived(entries.filter((e) => !!e.key).length);
  /** 类型筛选（条目模板库 Task 2）：七类型 chips，标签取自 ENTRY_TEMPLATES（用户可见名单一事实源）；
      单选再点取消（同分类 chips），与「密钥」独立叠加（AND） */
  let typeFilter = $state<string | null>(null);
  /** 七类型集合（chips 归桶/过滤共用） */
  const TEMPLATE_TYPES = new Set(ENTRY_TEMPLATES.map((t) => t.type));
  /** 审查 I-1：chips 归桶不能走 isLogin——它对 ENTRY_TYPES 外类型一律降级登录，
   *  会把 server/database/wifi 吸进「登录」桶（三类 chip 计数恒 0）。此处仅 ""/login
   *  与未知类型降级登录，七类各自归位；计数与过滤同源，永不漂移 */
  function typeBucket(entryType: string | null | undefined): string {
    const t = entryType ?? "";
    return t === "" || t === "login" || !TEMPLATE_TYPES.has(t) ? "login" : t;
  }
  /** 各类型计数（typeBucket 归桶） */
  const typeCounts = $derived.by(() => {
    const counts: Record<string, number> = {};
    for (const e of entries) {
      const t = typeBucket(e.entry_type);
      counts[t] = (counts[t] ?? 0) + 1;
    }
    return counts;
  });
  let phishConfirm: PhishFinding | null = $state(null);
  /** V43：复制密码前的仿冒确认（命中钓鱼标记时暂存，用户确认后才复制） */
  let phishCopyConfirm: { id: string; finding: PhishFinding } | null = $state(null);
  let trashQuery = $state("");
  let trashMulti = $state(false);
  let trashSelectedIds = $state<string[]>([]);
  let restoreBatchOpen = $state(false);
  let formOpen = $state(false);
  let editing: Entry | null = $state(null);
  let initialPassword: string | null = $state(null);
  let generatorOpen = $state(false);
  const consumeGeneratorOpen = createIncrementSignalGate(untrack(() => openGeneratorFrom));
  /** 宠物面板「密码生成器」点击 → 只响应本次挂载后的新信号 */
  $effect(() => {
    if (consumeGeneratorOpen(openGeneratorFrom)) generatorOpen = true;
  });

  /** 宠物面板「快速生成密码」→ 打开新建条目表单，预填密码 */
  $effect(() => {
    if (quickGeneratePassword) {
      generatorOpen = false;
      editing = null;
      initialPassword = quickGeneratePassword;
      quickGeneratePassword = null;
      formOpen = true;
    }
  });
  let deleteTarget: SafeEntry | null = $state(null);
  let detailTarget: SafeEntry | null = $state(null);
  /** 唯一清空函数（UI 入口：Task 5 空状态「清除搜索和筛选」按钮）：
   * 恢复输入框、分类、星标与健康筛选，并通知父级重新匹配。命名与行为不得改动。 */
  function clearSearchConditions() {
    query = "";
    category = "全部";
    favoriteOnly = false;
    healthFilter = null;
    typeFilter = null;
    keyOnly = false;
    onSearchInput("");
  }
  /** 3.6 删除撤销 toast：软删除后 2 秒内可撤销（从垃圾箱恢复） */
  let undoToast = $state<{ msg: string; ids: string[] } | null>(null);
  let undoTimer: ReturnType<typeof setTimeout> | undefined;
  let selectedId: string | null = $state(null);
  /** TOTP 扫码迁移二维码弹窗目标条目（提升到顶层渲染，避免卡片 hover transform 导致弹窗闪动） */
  let qrTarget: Entry | null = $state(null);
  /** 多选批量删除 */
  let multiSelect = $state(false);
  let selectedIds = $state<string[]>([]);
  let batchDeleteOpen = $state(false);
  let batchCatOpen = $state(false);
  let batchCatTargets = $state<string[]>([]);
  /** 重复密码组映射：entry id → { 组号, 组内条数 }（health.reused 组索引；组号 0 起） */
  const idGroup = $derived.by(() => {
    const m = new Map<string, { g: number; n: number }>();
    if (health) health.reused.forEach((group, i) => group.forEach((id) => m.set(id, { g: i, n: group.length })));
    return m;
  });
  /** 点击组徽章高亮的组号；null = 无高亮 */
  let highlightGroup: number | null = $state(null);
  let dupHighlightTimer: ReturnType<typeof setTimeout> | undefined;
  function toggleDupHighlight(group: number) {
    if (highlightGroup === group) {
      highlightGroup = null;
      clearTimeout(dupHighlightTimer);
    } else {
      highlightGroup = group;
      clearTimeout(dupHighlightTimer);
      dupHighlightTimer = setTimeout(() => (highlightGroup = null), 3000);
    }
  }
  function dupHighlightOf(id: string): boolean {
    const g = idGroup.get(id)?.g;
    return g !== undefined && highlightGroup === g;
  }
  let searchInput: HTMLInputElement | undefined = $state(undefined);
  /** 4.2 删除退场：先标记 leaving 播缩退场动画，等 150ms 后刷新移除，再清标记 */
  let deletingIds: string[] = $state([]);
  let purgeTarget: SafeEntry | null = $state(null);
  let purgeAllOpen = $state(false);
  /** Task 4 修复轮：展开「更多」菜单的条目 id。v-item 因内联 translateY 形成 stacking context，
   *  菜单浮层在卡内抬 z-index 无效，必须在包装层抬；堆叠关键路径不用 :has()（:has 已在非关键样式处解禁，堆叠路径仍规避旧 WebView 差异），
   *  改由 EntryCard.onMoreOpenChange 显式上抛，纯状态驱动，不动虚拟化定位数学。
   *  修复轮 2：误清防护放在子侧发射语义（EntryCard 只报真实开合，挂载/卸载不发
   *  心跳 false）——父侧 handler 若读 menuOpenId 做守卫，该读取发生在子卡 $effect
   *  追踪域内，会建立跨组件依赖搅乱虚拟列表（已复现），故此处保持无读取的直写形态 */
  let menuOpenId: string | null = $state(null);

  /** 打开垃圾箱时清除主列表键盘选中（原 MainView.openTrash 侧栏入口行为） */
  $effect(() => {
    if (view === "trash") selectedId = null;
  });

  /** 本面板自身打开的弹窗（MainView 侧栏级弹窗由 viewModalsOpen 单独判定） */
  const contentModalOpen = $derived(
    formOpen ||
      generatorOpen ||
      detailTarget !== null ||
      deleteTarget !== null ||
      purgeTarget !== null ||
      purgeAllOpen ||
      batchDeleteOpen ||
      batchCatOpen ||
      restoreBatchOpen
  );

  function onKeydown(e: KeyboardEvent) {
    if (e.defaultPrevented) return;
    const mod = e.ctrlKey || e.metaKey;
    if (mod && e.shiftKey && e.key.toLowerCase() === "f") {
      e.preventDefault();
      favoriteOnly = !favoriteOnly;
      return;
    }
    // 3.5 Ctrl+K / Ctrl+F 聚焦搜索
    if (mod && (e.key.toLowerCase() === "f" || e.key.toLowerCase() === "k")) {
      e.preventDefault();
      searchInput?.focus();
      searchInput?.select();
      return;
    }
    if (mod && e.key.toLowerCase() === "n") {
      e.preventDefault();
      openNew();
      return;
    }
    // 3.5 Ctrl+, 打开设置
    if (mod && e.key === ",") {
      e.preventDefault();
      onOpenSettings();
      return;
    }
    // 3.5 Ctrl+R 刷新列表
    if (mod && e.key.toLowerCase() === "r") {
      e.preventDefault();
      void refresh();
      return;
    }
    if (mod && e.key.toLowerCase() === "d") {
      e.preventDefault();
      void duplicateSelected();
      return;
    }
    if (mod && e.key.toLowerCase() === "l") {
      e.preventDefault();
      onLock();
      return;
    }
    if (e.key === "Escape") {
      // 先关本面板弹窗，再交由 MainView 关闭侧栏级视图（设置/帮助/健康/垃圾箱等）
      if (formOpen) formOpen = false;
      else if (generatorOpen) generatorOpen = false;
      else if (detailTarget) detailTarget = null;
      else if (deleteTarget) deleteTarget = null;
      else if (purgeTarget) purgeTarget = null;
      else if (purgeAllOpen) purgeAllOpen = false;
      else if (batchDeleteOpen) batchDeleteOpen = false;
      else if (batchCatOpen) batchCatOpen = false;
      else if (restoreBatchOpen) restoreBatchOpen = false;
      // 「更多」菜单展开中：Escape 只关菜单（EntryCard 自身的 window 监听负责，注册晚于本
      // handler、后触发），不退视图/不清多选——维持「先关最内层」分层。此处在事件回调里读
      // menuOpenId，不在任何 $effect 追踪域内，不产生上面注释警告的跨组件依赖
      else if (menuOpenId) return;
      else if (multiSelect) exitMulti();
      else if (trashMulti) exitTrashMulti();
      else onViewEscape();
      return;
    }
    // 输入控件内（输入框/文本域/下拉）不做方向键导航，交给浏览器
    const t = e.target as HTMLElement | null;
    const typing =
      t instanceof HTMLInputElement ||
      t instanceof HTMLTextAreaElement ||
      t instanceof HTMLSelectElement;
    // 页面级视图守卫（方向键不越界）；recent 不在内：最近页保留方向键导航
    if (
      typing ||
      contentModalOpen ||
      viewModalsOpen ||
      ["trash", "categories", "stats", "reused"].includes(view) ||
      multiSelect ||
      (e.key === "Enter" && t instanceof HTMLElement && Boolean(t.closest("button, a")))
    ) return;

    if (e.key === "?") {
      e.preventDefault();
      onOpenHelp();
      return;
    }

    const list = visible();
    if (list.length === 0) return;
    const idx = list.findIndex((x) => x.id === selectedId);
    if (e.key === "ArrowDown") {
      e.preventDefault();
      const next = idx < 0 ? 0 : (idx + 1) % list.length;
      selectedId = list[next].id;
      // 虚拟滚动下条目未必在 DOM，用 virtualizer 定位到索引
      get(virtualizer).scrollToIndex(next, { align: "center" });
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      const next = idx < 0 ? 0 : (idx - 1 + list.length) % list.length;
      selectedId = list[next].id;
      get(virtualizer).scrollToIndex(next, { align: "center" });
    } else if (e.key === "Enter" && idx >= 0) {
      e.preventDefault();
      detailTarget = list[idx];
    } else if (e.key === "Delete" && idx >= 0) {
      e.preventDefault();
      deleteTarget = list[idx];
    }
  }

  onMount(() => {
    window.addEventListener("keydown", onKeydown);
    return () => {
      window.removeEventListener("keydown", onKeydown);
      clearTimeout(bannerTimer);
    };
  });

  /** 排序：默认=收藏置顶+最近更新；其余按字段降序 */
  function sortList(list: SafeEntry[]): SafeEntry[] {
    const arr = [...list];
    switch (sortBy) {
      case "name":
        return arr.sort((a, b) => a.title.localeCompare(b.title, "zh"));
      case "used":
        return arr.sort((a, b) => b.last_used_at - a.last_used_at);
      case "updated":
        return arr.sort((a, b) => b.updated_at - a.updated_at);
      case "created":
        return arr.sort((a, b) => b.created_at - a.created_at);
      default:
        return arr.sort((a, b) => {
          if (a.favorite !== b.favorite) return a.favorite ? -1 : 1;
          return b.updated_at - a.updated_at;
        });
    }
  }

  /** Task 3 最近使用页的数据源：同一份 entries 里用过一次以上的条目，按 last_used_at 强制降序。
      不发起新请求、不建第二条渲染路径——与主列表共用虚拟化 + EntryCard */
  const recentHistoryEntries = $derived(
    entries.filter((entry) => entry.last_used_at > 0).sort((a, b) => b.last_used_at - a.last_used_at),
  );

  /** 纯函数：过滤可见条目（绝不写 $state，渲染期调用安全）。
      recent 视图下从最近历史取源并跳过 sortList，保持 last-used 倒序；
      分类 / 星标 / 健康 / 查询语法过滤照常生效 */
  function visible() {
    let list = view === "recent" ? recentHistoryEntries : entries;
    if (category !== "全部") list = list.filter((e) => e.categories.includes(category));
    if (favoriteOnly) list = list.filter((e) => e.favorite);
    // 密钥柜 Task 2：类型筛选「密钥」匹配密钥材料存在（SafeEntry.key 元数据视图）
    if (keyOnly) list = list.filter((e) => !!e.key);
    // 条目模板库 Task 2：七类型 chips，与计数同用 typeBucket 归桶（审查 I-1：server/database/wifi 各自归位）
    if (typeFilter) list = list.filter((e) => typeBucket(e.entry_type) === typeFilter);
    if (healthFilter) {
      const ids = new Set<string>();
      if (health) {
        if (healthFilter === "weak") health.weak.forEach((w) => ids.add(w.id));
        else if (healthFilter === "reused") health.reused.flat().forEach((id) => ids.add(id));
        else if (healthFilter === "similar") health.similar.flat().forEach((id) => ids.add(id));
        else if (healthFilter === "stale") health.stale.forEach((id) => ids.add(id));
        else if (healthFilter === "pwned") health.pwned.forEach((id) => ids.add(id));
        else if (healthFilter === "http") health.insecure_http.forEach((id) => ids.add(id));
        else health.expired.forEach((id) => ids.add(id));
      }
      list = list.filter((e) => ids.has(e.id));
    }
    // V41：语法过滤（文本部分已由 MainView 客户端匹配，此处只做语法记号过滤）
    const q = query.trim();
    if (!q) return view === "recent" ? list : sortList(list);
    const { category: catFilter, favorite: favFilter, health: healthFilters } = parseSearchQuery(q);
    // 搜索语法过滤
    if (catFilter) list = list.filter((e) => e.categories.includes(catFilter));
    if (favFilter !== null) list = list.filter((e) => e.favorite === favFilter);
    if (healthFilters.size > 0 && health) {
      const ids = new Set<string>();
      if (healthFilters.has("weak")) health.weak.forEach((w) => ids.add(w.id));
      if (healthFilters.has("reused")) health.reused.flat().forEach((id) => ids.add(id));
      if (healthFilters.has("similar")) health.similar.flat().forEach((id) => ids.add(id));
      if (healthFilters.has("stale")) health.stale.forEach((id) => ids.add(id));
      if (healthFilters.has("expired")) health.expired.forEach((id) => ids.add(id));
      if (healthFilters.has("pwned")) health.pwned.forEach((id) => ids.add(id));
      if (healthFilters.has("http")) health.insecure_http.forEach((id) => ids.add(id));
      list = list.filter((e) => ids.has(e.id));
    }
    return view === "recent" ? list : sortList(list);
  }

  /** 5a 虚拟滚动：只渲染视口 + overscan 5，DOM 节点稳定在 ~15 个。
      count 必须以数字经 setOptions 推送（svelte-virtual 不复性地跟踪 getter 选项）；
      measureElement 用 action 绑定（bind:this 会把实例方法覆盖成元素，破坏 ResizeObserver 测量）。 */
  let scrollEl: HTMLDivElement | undefined = $state(undefined);
  const visibleList = $derived(visible());
  /** Task 5 空状态分类信号：entries 是 MainView.applySearch 按「查询文本」过滤后的列表，
   *  无文本查询时它才等于全库——因此文本查询下的 entries.length === 0 是「零结果」
   *  而非「空库」，两个空态必须区分（简报 test 2 钉死：搜不到要给一键清空，不是新建） */
  const hasTextQuery = $derived(parseSearchQuery(query).text.trim() !== "");
  /** 空库：全库就没有条目（无文本查询时的 entries 即全量），可放心引导新建/导入 */
  const vaultEmpty = $derived(entries.length === 0 && !hasTextQuery);
  const virtualizer = createVirtualizer<HTMLElement, HTMLElement>({
    getScrollElement: () => scrollEl ?? null,
    count: 0,
    estimateSize: () => 100,
    overscan: 5,
    getItemKey: (i) => visibleList[i]?.id ?? i,
  });
  function measureVItem(node: HTMLElement) {
    get(virtualizer).measureElement(node);
  }
  $effect(() => {
    // 依赖 scrollEl：切换视图（垃圾箱↔主列表）时滚动容器重挂载，这里重新解析 scroll element
    void scrollEl;
    get(virtualizer).setOptions({ count: visibleList.length });
  });

  function issuesOf(e: SafeEntry): string[] {
    const out: string[] = [];
    if (!health) return out;
    if (health.weak.some((w) => w.id === e.id)) out.push("weak");
    if (health.reused.some((g) => g.includes(e.id))) out.push("reused");
    if (health.expired.includes(e.id)) out.push("expired");
    if (health.similar.some((g) => g.includes(e.id))) out.push("similar");
    if (health.stale.includes(e.id)) out.push("stale");
    if (health.pwned.includes(e.id)) out.push("pwned");
    if (health.insecure_http.includes(e.id)) out.push("http");
    if (health.phishing.some((p) => p.entry_id === e.id)) out.push("phish");
    return out;
  }

  function phishOf(id: string): PhishFinding | undefined {
    return health?.phishing.find((p) => p.entry_id === id);
  }

  /** V43：复制前仿冒检测——发现钓鱼标记则弹确认，用户确认后才复制 */
  async function copyPasswordGated(id: string) {
    const f = await api.phishCheck(id).catch(() => null);
    if (f) { phishCopyConfirm = { id, finding: f }; return; }
    // Task 3：生物验证失败走主密码回退确认（仅重试一次）
    await runProtectedAction(GateActions.copyPassword, (t) => api.copyPassword(id, t));
  }

  function openNew() {
    editing = null;
    initialPassword = null;
    formOpen = true;
  }

  async function openEdit(e: SafeEntry) {
    // 生物验证已下沉到后端 get_entry（hello_confirm 开启时强制，30s 宽限），
    // 前端不再预检避免二次弹窗；验证失败返回 Err，静默中止
    // 编辑才取完整明文（表单需密码/TOTP）
    try {
      editing = await runProtectedAction(GateActions.getEntry, (t) => api.getEntry(e.id, t));
    } catch { return; }
    initialPassword = null;
    formOpen = true;
  }

  /** 搜索框 Enter（VaultToolbar.onSearchEnter，原搜索框 Enter 分支逻辑上提）：
      当前选中项在可见列表则打开它，否则打开第一个可见条目 */
  function openFirstVisible() {
    const list = visible();
    if (list.length === 0) return;
    const idx = list.findIndex((x) => x.id === selectedId);
    void openEdit(idx >= 0 ? list[idx] : list[0]);
  }

  /** Ctrl+D：复制选中条目为新条目 */
  async function duplicateSelected() {
    const list = visible();
    const idx = list.findIndex((x) => x.id === selectedId);
    if (idx < 0) return;
    let src: Entry | null = null;
    try {
      // Task 3：生物验证失败走主密码回退确认（仅重试一次）
      src = await runProtectedAction(GateActions.getEntry, (t) => api.getEntry(list[idx].id, t));
    } catch { return; }  // 验证取消/回退未通过，中止复制
    if (!src) return;
    await api.createEntry({
      entry_type: src.entry_type ?? "",
      title: src.title,
      username: src.username,
      password: src.password,
      url: src.url,
      notes: src.notes,
      categories: src.categories,
      totp_secret: src.totp_secret,
      totp_algorithm: src.totp_algorithm,
      totp_digits: src.totp_digits,
      totp_period: src.totp_period,
      custom_fields: src.custom_fields ?? [],
    });
    selectedId = null;
    await refresh();
  }

  async function onSaved() {
    formOpen = false;
    await refresh();
  }

  function onDelete(e: SafeEntry) {
    deleteTarget = e;
  }

  /** 3.6 删除后 2 秒可撤销 toast（软删除 → 从垃圾箱恢复） */
  function showUndoToast(msg: string, ids: string[]) {
    undoToast = { msg, ids };
    clearTimeout(undoTimer);
    undoTimer = setTimeout(() => (undoToast = null), 2000);
  }
  async function undoDelete() {
    clearTimeout(undoTimer);
    const t = undoToast;
    undoToast = null;
    if (!t) return;
    try {
      if (t.ids.length === 1) await api.trashRestore(t.ids[0]);
      else await api.restoreMany(t.ids);
      await refresh();
    } catch { /* 撤销失败：条目可能已永久清除，静默 */ }
  }

  async function confirmDelete() {
    if (!deleteTarget) return;
    const e = deleteTarget;
    deleteTarget = null;
    deletingIds = [...deletingIds, e.id];
    await api.deleteEntry(e.id);
    await new Promise((r) => setTimeout(r, 150));
    await refresh();
    deletingIds = deletingIds.filter((id) => id !== e.id);
    showUndoToast(`已删除「${e.title}」`, [e.id]);
  }

  /** 单击打开详情并同步键盘光标；Ctrl/⌘+点击进入多选并勾选；多选模式下单击仅切换勾选；
   *  回退确认框未决时忽略点击（验证优先） */
  function cardClick(ev: MouseEvent | KeyboardEvent, e: SafeEntry) {
    // 回退确认框未决时忽略列表点击:验证流程优先,不产生「取消被无视」的穿透感(规格 §③)
    if (isGatePending()) return;
    if (ev.ctrlKey || ev.metaKey) {
      ev.preventDefault();
      if (!multiSelect) {
        selectedId = null;
        selectedIds = [];
        multiSelect = true;
      }
      toggleSelect(e.id);
      return;
    }
    if (multiSelect) toggleSelect(e.id);
    else { selectedId = e.id; detailTarget = e; }
  }

  async function toggleFavorite(e: SafeEntry) {
    await api.setFavorite(e.id, !e.favorite);
    await refresh();
  }

  /** 多选模式：进入/退出 */
  function toggleMulti() {
    if (multiSelect) {
      exitMulti();
    } else {
      selectedId = null;
      selectedIds = [];
      multiSelect = true;
    }
  }
  function exitMulti() {
    multiSelect = false;
    selectedIds = [];
    selectedId = null;
  }
  function toggleSelect(id: string) {
    selectedIds = selectedIds.includes(id)
      ? selectedIds.filter((x) => x !== id)
      : [...selectedIds, id];
  }
  function toggleAll() {
    const vis = visible();
    const all = vis.length > 0 && vis.every((e) => selectedIds.includes(e.id));
    selectedIds = all ? [] : vis.map((e) => e.id);
  }
  async function confirmBatchDelete() {
    batchDeleteOpen = false;
    const ids = selectedIds;
    if (ids.length === 0) return;
    deletingIds = [...deletingIds, ...ids];
    await api.deleteEntries(ids);
    await new Promise((r) => setTimeout(r, 150));
    await refresh();
    deletingIds = deletingIds.filter((id) => !ids.includes(id));
    exitMulti();
    showUndoToast(`已删除 ${ids.length} 条`, ids);
  }

  /** 批量改分类 */
  async function confirmBatchCat() {
    batchCatOpen = false;
    const ids = selectedIds;
    if (ids.length === 0) return;
    for (const id of ids) {
      try {
        const full = await runProtectedAction(GateActions.getEntry, (t) => api.getEntry(id, t));
        await api.updateEntry({ ...full, categories: [...batchCatTargets] });
      } catch { /* 条目已不存在，跳过 */ }
    }
    exitMulti();
    await refresh();
  }

  async function restoreFromTrash(id: string) {
    await api.trashRestore(id);
    await refresh();
  }

  /** 垃圾箱检索：标题 / 用户名 / 网址 */
  const filteredTrash = $derived.by(() => {
    const q = trashQuery.trim().toLowerCase();
    if (!q) return trash;
    return trash.filter(
      (t) =>
        t.title.toLowerCase().includes(q) ||
        t.username.toLowerCase().includes(q) ||
        t.url.toLowerCase().includes(q)
    );
  });

  /** 垃圾箱批量恢复 */
  function toggleTrashMulti() {
    if (trashMulti) {
      exitTrashMulti();
    } else {
      trashMulti = true;
      trashSelectedIds = [];
    }
  }
  function exitTrashMulti() {
    trashMulti = false;
    trashSelectedIds = [];
  }
  function toggleSelectTrash(id: string) {
    trashSelectedIds = trashSelectedIds.includes(id)
      ? trashSelectedIds.filter((x) => x !== id)
      : [...trashSelectedIds, id];
  }
  function toggleAllTrash() {
    const list = filteredTrash;
    const all = list.length > 0 && list.every((t) => trashSelectedIds.includes(t.id));
    trashSelectedIds = all ? [] : list.map((t) => t.id);
  }
  async function confirmRestoreBatch() {
    restoreBatchOpen = false;
    const ids = trashSelectedIds;
    if (ids.length === 0) return;
    await api.restoreMany(ids);
    exitTrashMulti();
    await refresh();
  }

  async function confirmPurge() {
    if (!purgeTarget) return;
    await api.trashPurge(purgeTarget.id);
    purgeTarget = null;
    await refresh();
  }

  async function confirmPurgeAll() {
    const n = await api.trashPurgeAll();
    purgeAllOpen = false;
    await refresh();
  }

  function useGenerated(p: string) {
    generatorOpen = false;
    editing = null;
    initialPassword = p;
    formOpen = true;
  }

  function deleteDate(e: SafeEntry): string {
    return e.deleted_at ? new Date(e.deleted_at * 1000).toLocaleString("zh-CN") : "";
  }

  /** NAS 同步横幅：暂停（密钥不匹配）或冲突时提示。仅挂载时查询一次（保持薄）；
      冲突的「知道了」会同步清除后端 conflict_flag，确认后不再于下次启动复发 */
  let syncPaused = $state(false);
  let syncConflict = $state(false);
  let syncBannerDismissed = $state(false);
  onMount(() => {
    void api
      .syncStatus()
      .then((s) => {
        syncPaused = s.configured && s.phase === "paused_key_mismatch";
        syncConflict = s.configured && s.conflict_flag;
      })
      .catch(() => {}); // 未解锁/后端异常时静默，不挡主界面
  });

  /** I2：冲突横幅「知道了」先请后端清 conflict_flag（需解锁态），再本地消隐。
      后端失败不阻塞消隐（横幅可能于下次启动重现，可再次确认）；暂停相位无旗标，直接消隐 */
  function ackSyncBanner(): void {
    bannerOpen = false;
    clearTimeout(bannerTimer);
    if (syncConflict) {
      void api
        .syncAckConflict()
        .then(() => {
          syncConflict = false;
        })
        .catch(() => {})
        .finally(() => {
          syncBannerDismissed = true;
        });
    } else {
      syncBannerDismissed = true;
    }
  }

  /** banner 临时展开态:点铃铛展开,8s 自动收起;同步异常确认后不自动收(用户显式「知道了」) */
  let bannerOpen = $state(false);
  let bannerTimer: ReturnType<typeof setTimeout> | undefined;
  function toggleBanner() {
    bannerOpen = !bannerOpen;
    clearTimeout(bannerTimer);
    // 同步异常（暂停/冲突）需用户显式「知道了」确认，不自动收起；仅备份提醒走 8s 自动收起
    if (bannerOpen && !((syncPaused || syncConflict) && !syncBannerDismissed)) {
      bannerTimer = setTimeout(() => (bannerOpen = false), 8_000);
    }
  }
</script>

<section class="content">
  {#if view === "reused"}
    <ReusedPasswords
      groups={health?.reused ?? null}
      entries={reusedEntries}
      onOpenEntry={(entry) => (detailTarget = entry)}
    />
  {:else if view === "trash"}
    <div class="content-header vault-header">
      <div class="head-top">
        <div class="head-left">
          <h2>垃圾箱</h2>
          <span class="count result-count" aria-live="polite">{filteredTrash.length} 条</span>
        </div>
        <div class="head-right">
          {#if trashMulti}
            <button class="btn-secondary" onclick={toggleAllTrash}>全选</button>
            <button class="btn-primary" onclick={() => (restoreBatchOpen = true)} disabled={trashSelectedIds.length === 0}>
              <Icon name="rotate-ccw" size={14} /> 恢复所选 ({trashSelectedIds.length})
            </button>
            <button class="btn-secondary" onclick={exitTrashMulti}><Icon name="x" size={14} /> 取消</button>
          {:else}
            <button class="btn-secondary" onclick={toggleTrashMulti}>
              <Icon name="check" size={14} /> 多选
            </button>
            <button class="btn-secondary" onclick={() => (view = "vault")}>
              <Icon name="x" size={14} /> 返回
            </button>
            {#if trash.length > 0}
              <button class="btn-danger" onclick={() => (purgeAllOpen = true)}>
                <Icon name="trash" size={14} /> 清空垃圾箱
              </button>
            {/if}
          {/if}
        </div>
      </div>
      {#if trash.length > 0}
        <div class="search-box">
          <span class="icon"><Icon name="search" size={15} /></span>
          <input bind:value={trashQuery} placeholder="搜索标题、用户名或网址" />
        </div>
      {/if}
    </div>
    <div class="content-scroll">
    {#if filteredTrash.length === 0}
      <div class="empty">
        <Icon name="archive" size={44} />
        <p>{trash.length === 0 ? "垃圾箱是空的" : "没有匹配的条目"}</p>
      </div>
    {:else}
      <div class="card-list">
        {#each filteredTrash as t (t.id)}
          <div class="trash-item" class:multi={trashMulti} role="button" tabindex="0" onclick={() => trashMulti && toggleSelectTrash(t.id)} onkeydown={(e) => { if ((e.key === 'Enter' || e.key === ' ') && trashMulti) { e.preventDefault(); toggleSelectTrash(t.id); } }}>
            {#if trashMulti}
              <span class="entry-check" class:checked={trashSelectedIds.includes(t.id)} aria-hidden="true"></span>
            {/if}
            <div class="icon-badge">
              {siteMonogram(t.title, t.url) ?? (t.title.trim().charAt(0) || "?")}
            </div>
            <div class="entry-main">
              <div class="entry-title">{t.title}</div>
              <div class="entry-sub">
                {#if t.username}<span>{t.username}</span>{/if}
                <span class="muted">删除于 {deleteDate(t)}</span>
              </div>
            </div>
            {#if !trashMulti}
              <div class="entry-actions">
                <button class="btn-secondary btn-icon" title="恢复" onclick={() => restoreFromTrash(t.id)}>
                  <Icon name="rotate-ccw" size={14} /> 恢复
                </button>
                <button class="btn-danger btn-icon" title="永久删除" aria-label="永久删除" onclick={() => (purgeTarget = t)}>
                  <Icon name="trash" size={14} />
                </button>
              </div>
            {/if}
          </div>
        {/each}
      </div>
    {/if}
    </div>
  {:else if view === "categories"}
    <CategoryManager
      {settings}
      entries={entries}
      onclose={() => (view = "vault")}
      onsaved={() => { onSettingsUpdated(); void refresh(); }}
    />
  {:else if view === "stats"}
    <StatsPanel
      entries={entries}
      health={health}
      onclose={() => (view = "vault")}
      onSelectCategory={(c) => { category = c; view = "vault"; }}
    />
  {:else}
    <div class="content-header vault-header">
      <div class="head-title-line">
        <div class="head-left">
          <h2>{view === "recent" ? "最近使用" : "我的密码"}</h2>
          <span class="count result-count" aria-live="polite">{(view === "recent" ? recentHistoryEntries : entries).length} 条</span>
        </div>
        <VaultToolbar
          bind:query
          bind:sortBy
          bind:healthFilter
          bind:typeFilter
          bind:category
          bind:favoriteOnly
          bind:keyOnly
          bind:searchInput
          {health}
          {typeCounts}
          {keyCount}
          {sortedCategories}
          hasEntries={entries.length > 0}
          {viewModalsOpen}
          {onSearchInput}
          onSearchEnter={openFirstVisible}
          onClearAll={clearSearchConditions}
        />
        <div class="head-actions">
          {#if multiSelect}
            <button class="btn-secondary" onclick={toggleAll}>
              <Icon name="check" size={14} /> 全选
            </button>
            <button class="btn-secondary" onclick={() => { batchCatTargets = []; batchCatOpen = true; }} disabled={selectedIds.length === 0}>
              <Icon name="tag" size={14} /> 改分类
            </button>
            <button class="btn-danger-solid" onclick={() => (batchDeleteOpen = true)} disabled={selectedIds.length === 0}>
              <Icon name="trash" size={14} /> 删除所选 ({selectedIds.length})
            </button>
            <button class="btn-secondary" onclick={exitMulti}>
              <Icon name="x" size={14} /> 取消
            </button>
          {:else}
            <button class="btn-icon head-action-btn" title="新增" aria-label="新增" onclick={openNew}><Icon name="plus" size={15} /></button>
            <button class="btn-icon head-action-btn" title="生成密码" aria-label="生成密码" onclick={() => (generatorOpen = true)}><Icon name="dice" size={15} /></button>
            <button class="btn-icon head-action-btn" title="多选" aria-label="多选" onclick={toggleMulti}><Icon name="check" size={15} /></button>
          {/if}
          {#if ((syncPaused || syncConflict) && !syncBannerDismissed) || backupBanner}
            <button class="btn-icon head-action-btn banner-bell" title={syncPaused ? "同步已暂停" : syncConflict ? "同步冲突" : "备份提醒"} aria-label={syncPaused ? "同步已暂停" : syncConflict ? "同步冲突" : "备份提醒"} onclick={toggleBanner}>
              <Icon name="alert" size={15} />
            </button>
          {/if}
        </div>
      </div>
      {#if bannerOpen && (((syncPaused || syncConflict) && !syncBannerDismissed) || backupBanner)}
        <div class="compact-banner" role="status">
          <span>{syncPaused ? "⚠️ 同步已暂停：远程密钥不匹配" : syncConflict ? "⚠️ 同步冲突：本机版本已备份，已采用远程版本" : "尚未导出过加密备份，建议在「设置 → 加密备份」中导出并妥善保管。"}</span>
          {#if !(syncPaused || syncConflict)}
            <button class="btn-icon" title="关闭" aria-label="关闭" onclick={() => { backupBanner = false; bannerOpen = false; clearTimeout(bannerTimer); }}><Icon name="x" size={13} /></button>
          {:else}
            <button type="button" class="btn-secondary" onclick={ackSyncBanner}>知道了</button>
          {/if}
        </div>
      {/if}
      {#if entries.length > 0}
        {#if health && breachSkipped > 0}
          <div class="banner"><span>⚠️ {breachSkipped} 组前缀因响应过大未检测，结果可能不完整</span></div>
        {/if}
      {/if}
      {#if view !== "recent"}
        <!-- 头部紧凑化 2026-08-28：最近使用并入玻璃头部为单行条（spec §1）。
             onOpenHistory 打开完整最近历史页；onOpenEntry 走既有 detailTarget 详情弹层 -->
        <RecentWorkspace
          entries={entries}
          nowSeconds={Math.floor(Date.now() / 1000)}
          onOpenHistory={() => (view = "recent")}
          onOpenEntry={(entry) => (detailTarget = entry)}
        />
      {/if}
    </div>

    <div class="content-scroll" bind:this={scrollEl}>
    {#if visibleList.length === 0}
      <div class="empty art-empty">
        <GlyphField seed={11} />
        <div class="art-orb" aria-hidden="true">
          {#if vaultEmpty}
            <!-- 保险库空态：钥匙插孔插图 -->
            <svg viewBox="0 0 96 96" width="44" height="44" fill="none" stroke="currentColor" stroke-width="6" stroke-linecap="round" stroke-linejoin="round">
              <circle cx="30" cy="46" r="16" />
              <path d="M43 46h33" />
              <path d="M64 46v-9m-8 9v7" />
            </svg>
          {:else}
            <!-- 搜索无结果：放大镜插图 -->
            <svg viewBox="0 0 96 96" width="44" height="44" fill="none" stroke="currentColor" stroke-width="6" stroke-linecap="round">
              <circle cx="42" cy="42" r="20" />
              <path d="M57 57l17 17" />
            </svg>
          {/if}
        </div>
        <p class="art-title">{vaultEmpty ? "保险库还是空的" : "没有匹配的条目"}</p>
        {#if vaultEmpty}
          <p class="art-sub">点击右上角「新增」，把第一条密码存进你的密语保险库</p>
        {:else}
          <p class="art-sub">试试换个关键词（支持拼音、模糊匹配）</p>
        {/if}
        <!-- Task 5 三类互斥的可执行空状态（visibleList.length === 0 已由外层保证）：
             1) 空库（vaultEmpty：entries 为空且无文本查询）→ 新建第一张卡片 / 导入密码（去向：设置）
             2) 有库但选中分类为空（category ≠ 全部，且无查询/星标/健康筛选）→ 分类内新建
             3) 其余零结果（含文本/语法搜索零结果、组合筛选零结果）→ 一键清除搜索与筛选
                （复用 security-foundation 的 clearSearchConditions，与条件标签行的单条件移除互补，互不替代） -->
        {#if vaultEmpty}
          <div class="empty-actions">
            <button type="button" class="btn-primary" onclick={openNew}>
              <Icon name="plus" size={14} /> 新建第一张卡片
            </button>
            <button type="button" class="btn-secondary" onclick={onOpenSettings} title="在设置中导入密码">
              <Icon name="download" size={14} /> 导入密码
            </button>
          </div>
          <p class="art-sub empty-dest">在设置中导入密码</p>
        {:else if entries.length > 0 && category !== "全部" && !query && !favoriteOnly && !healthFilter}
          <div class="empty-actions">
            <button type="button" class="btn-primary" onclick={openNew}>
              <Icon name="plus" size={14} /> 在「{category}」中新建卡片
            </button>
          </div>
        {:else}
          <div class="empty-actions">
            <button type="button" class="btn-secondary" onclick={clearSearchConditions}>
              <Icon name="x" size={14} /> 清除搜索和筛选
            </button>
          </div>
        {/if}
      </div>
    {:else}
      <!-- 5a 虚拟滚动：卡片高度多变（TOTP/徽章），高度交给 ResizeObserver 实测，estimateSize 仅作初始占位 -->
      <div class="v-space" style:height={`${$virtualizer.getTotalSize()}px`}>
        {#each $virtualizer.getVirtualItems() as item (item.key)}
          {@const e = visibleList[item.index]}
          {#if e}
          <div class="v-item" class:more-open={menuOpenId === e.id} data-index={item.index} use:measureVItem style:transform={`translateY(${item.start}px)`}>
            <EntryCard
              entry={e}
              onMoreOpenChange={(open) => (menuOpenId = open ? e.id : null)}
              hit={hitMap.get(e.id)}
              style="--order: {Math.min(item.index, 12)}"
              leaving={deletingIds.includes(e.id)}
              issues={issuesOf(e)}
              dupGroup={idGroup.get(e.id)?.g}
              dupCount={idGroup.get(e.id)?.n}
              dupHighlight={dupHighlightOf(e.id)}
              onDupBadge={() => { const g = idGroup.get(e.id)?.g; if (g !== undefined) toggleDupHighlight(g); }}
              selected={selectedId === e.id}
              clearSeconds={settings.clipboard_clear_seconds}
              multi={multiSelect}
              checked={selectedIds.includes(e.id)}
              onclick={(ev) => cardClick(ev, e)}
              onCopy={() => void copyPasswordGated(e.id)}
              onPhishCopy={(f) => (phishCopyConfirm = { id: e.id, finding: f })}
              onEdit={() => openEdit(e)}
              onDelete={() => onDelete(e)}
              onFavorite={() => toggleFavorite(e)}
              onDetail={() => { if (!isGatePending()) detailTarget = e; }}
              onQrOpen={async () => {
                try {
                  qrTarget = await runProtectedAction(GateActions.getEntry, (t) => api.getEntry(e.id, t));
                } catch { /* 验证取消/失败 */ }
              }}
              phish={phishOf(e.id)}
              onPhishOpen={(f) => (phishConfirm = f)}
            />
          </div>
          {/if}
        {/each}
      </div>
    {/if}
    </div>
  {/if}
</section>

{#if qrTarget?.totp_secret}
  <StaticQR
    text={buildOtpauthUri(qrTarget.totp_secret, qrTarget.title, qrTarget.username, qrTarget.totp_algorithm, qrTarget.totp_digits, qrTarget.totp_period)}
    title="TOTP 扫码迁移"
    hint="用手机上的身份验证器 App（Google Authenticator / 1Password 等）扫描，即可把该账户添加到手机。二维码内含密钥，仅本地生成，请勿截图外传。"
    onclose={() => (qrTarget = null)}
  />
{/if}

{#if formOpen}
  <EntryForm {editing} {categories} {initialPassword} onclose={() => (formOpen = false)} onsaved={onSaved} clearSeconds={settings.clipboard_clear_seconds} />
{/if}
{#if generatorOpen}
  <PasswordGenerator onclose={() => (generatorOpen = false)} onuse={useGenerated} clearSeconds={settings.clipboard_clear_seconds} />
{/if}
{#if detailTarget}
  <!-- 同上：复制 feed 在 EntryDetail 内部 -->
  <EntryDetail
    entry={detailTarget}
    phish={detailTarget ? phishOf(detailTarget.id) : undefined}
    onPhishOpen={(f) => (phishConfirm = f)}
    onclose={() => (detailTarget = null)}
    clearSeconds={settings.clipboard_clear_seconds}
    onEdit={() => { if (detailTarget) { const e = detailTarget; detailTarget = null; openEdit(e); } }}
    onCopy={() => { if (detailTarget) void copyPasswordGated(detailTarget.id); }}
    onPhishCopy={(f) => { if (detailTarget) phishCopyConfirm = { id: detailTarget.id, finding: f }; }}
    onUpdated={async (id) => {
      const fresh = await refresh();
      detailTarget = fresh?.find((e) => e.id === id) ?? null;
    }}
  />
{/if}
{#if deleteTarget}
  <ConfirmModal
    title="移入垃圾箱"
    message={`确定将「${deleteTarget.title}」移入垃圾箱？可随时从垃圾箱恢复。`}
    confirmText="移入"
    onConfirm={confirmDelete}
    onCancel={() => (deleteTarget = null)}
  />
{/if}
{#if purgeTarget}
  <ConfirmModal
    title="永久删除"
    message={`确定永久删除「${purgeTarget.title}」？此操作不可撤销。`}
    confirmText="永久删除"
    onConfirm={confirmPurge}
    onCancel={() => (purgeTarget = null)}
  />
{/if}
{#if purgeAllOpen}
  <ConfirmModal
    title="清空垃圾箱"
    message={`确定清空垃圾箱中的 ${trash.length} 条条目？此操作不可撤销。`}
    confirmText="清空"
    onConfirm={confirmPurgeAll}
    onCancel={() => (purgeAllOpen = false)}
  />
{/if}
{#if batchDeleteOpen}
  <ConfirmModal
    title="批量删除"
    message={`确定将选中的 ${selectedIds.length} 条条目移入垃圾箱？可随时从垃圾箱恢复。`}
    confirmText="移入"
    onConfirm={confirmBatchDelete}
    onCancel={() => (batchDeleteOpen = false)}
  />
{/if}
{#if batchCatOpen}
  <div class="modal-backdrop" out:fade={{ duration: prefersReducedMotion.current ? 0 : 150 }}>
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="modal" onclick={(e) => e.stopPropagation()}>
      <div class="modal-head">
        <h2>批量改分类</h2>
        <button class="btn-icon" title="关闭" aria-label="关闭" onclick={() => (batchCatOpen = false)}><Icon name="x" size={15} /></button>
      </div>
      <label class="field">设为分类（可多选）
        <div class="filter-chips">
          {#each categories as c}
            <button type="button" class="chip" class:active={batchCatTargets.includes(c)}
              onclick={() => { batchCatTargets = batchCatTargets.includes(c) ? batchCatTargets.filter((x) => x !== c) : [...batchCatTargets, c]; }}>
              {c}
            </button>
          {/each}
        </div>
      </label>
      <span class="hint">将选中的 {selectedIds.length} 条条目的分类设为所选（不选则清空）。</span>
      <div class="row">
        <button class="btn-primary" onclick={confirmBatchCat}>确认设置</button>
        <button class="btn-secondary" onclick={() => (batchCatOpen = false)}>取消</button>
      </div>
    </div>
  </div>
{/if}
{#if restoreBatchOpen}
  <ConfirmModal
    title="批量恢复"
    message={`确定恢复选中的 ${trashSelectedIds.length} 条条目？`}
    confirmText="恢复"
    onConfirm={confirmRestoreBatch}
    onCancel={() => (restoreBatchOpen = false)}
  />
{/if}
{#if phishConfirm}
  <ConfirmModal
    title="疑似仿冒域名"
    message={`⚠ 这个网址（${phishConfirm.url}）疑似仿冒「${phishConfirm.trusted}」——${PHISH_KIND_TEXT[phishConfirm.kind]}，很可能是钓鱼站点。确认要打开吗？`}
    confirmText="仍要打开"
    onConfirm={() => { const f = phishConfirm; if (f) void openUrl(f.url); phishConfirm = null; }}
    onCancel={() => (phishConfirm = null)}
  />
{/if}
{#if phishCopyConfirm}
  <ConfirmModal
    title="疑似仿冒域名"
    message={`⚠ 这个网址（${phishCopyConfirm.finding.url}）疑似仿冒「${phishCopyConfirm.finding.trusted}」——${PHISH_KIND_TEXT[phishCopyConfirm.finding.kind]}。确认仍要复制其密码吗？`}
    confirmText="仍要复制"
    onConfirm={async () => {
      const t = phishCopyConfirm;
      phishCopyConfirm = null;
      if (t) { try { await runProtectedAction(GateActions.copyPassword, (tk) => api.copyPassword(t.id, tk)); } catch { /* ignored */ } }
    }}
    onCancel={() => (phishCopyConfirm = null)}
  />
{/if}
{#if undoToast}
  <div class="undo-toast" role="status" transition:fade|local={{ duration: 150 }}>
    <span>{undoToast.msg}</span>
    <button class="btn-ghost" onclick={() => void undoDelete()}>撤销</button>
  </div>
{/if}
