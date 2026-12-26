<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { api } from "$lib/api";
  import { parseSearchQuery } from "$lib/search-syntax";
  import { matchEntry, type EntryHit } from "$lib/entry-match";
  import { petStore } from "$lib/pet/pet-store.svelte.ts";
  import { createIncrementSignalGate } from "$lib/increment-signal";
  import type { Entry, SafeEntry, HealthReport, Settings, View } from "$lib/types";
  import { resolveTheme } from "$lib/theme";
  import Icon from "$lib/components/common/Icon.svelte";
  import Sidebar from "$lib/components/Sidebar.svelte";
  import MainContent from "$lib/components/MainContent.svelte";
  import SettingsPanel from "$lib/components/settings/Settings.svelte";
  import HelpAbout from "$lib/components/HelpAbout.svelte";
  import HealthPanel from "$lib/components/health/HealthPanel.svelte";
  import ChangePasswordAssistant from "$lib/components/settings/ChangePasswordAssistant.svelte";
  import MergeDuplicates from "$lib/components/health/MergeDuplicates.svelte";
  import TimeMachine from "$lib/components/timemachine/TimeMachine.svelte";

  let { settings, onLock, onAppearanceChange, onToggleTheme, onSettingsUpdated, openHealthFromPet = 0, openGeneratorFrom = 0, quickGeneratePassword = $bindable(null) }: {
    settings: Settings;
    onLock: () => void;
    onAppearanceChange: (next: Settings) => Promise<void>;
    onToggleTheme: () => void;
    onSettingsUpdated: () => void;
    openHealthFromPet?: number;
    openGeneratorFrom?: number;
    quickGeneratePassword?: string | null;
  } = $props();

  /** 数据层：主列表条目 / 分类 / 健康报告 / 垃圾箱 —— 侧栏徽标与主面板共享，归属本组件 */
  let entries: SafeEntry[] = $state([]);
  let allEntries: SafeEntry[] = $state([]);
  let reusedEntries: SafeEntry[] = $state([]);
  let categories: string[] = $state([]);
  let health: HealthReport | null = $state(null);
  let trash: SafeEntry[] = $state([]);
  let dupGroupCount = $state(0);
  let breachChecking = $state(false);
  let breachProgress = $state({ done: 0, total: 0 });
  /** HIBP 未完整读取的前缀组数（>0 表示结果可能不完整） */
  let breachSkipped = $state(0);
  let backupBanner = $state(false);
  let backupChecked = false;

  /** 视图状态：当前面板 + 搜索 query + 过滤（MainContent 通过 bind 读写同一份状态） */
  let query = $state("");
  let category = $state("全部");
  let healthFilter: "weak" | "reused" | "expired" | "similar" | "stale" | "pwned" | "http" | null = $state(null);
  /** 内容页视图（单一事实源，types.ts 导出）：与弹层布尔（settings/help/health/merge/timeMachine）分层 */
  let view: View = $state("vault");
  let healthOpen = $state(false);
  const consumeHealthOpen = createIncrementSignalGate(untrack(() => openHealthFromPet));
  /** 宠物面板「健康一句话」点击 → 只响应本次挂载后的新信号 */
  $effect(() => {
    if (consumeHealthOpen(openHealthFromPet)) {
      view = "vault";
      timeMachineOpen = false;
      healthOpen = true;
    }
  });
  let mergeOpen = $state(false);
  /** 时间机器页（全库快照浏览/恢复）：与其它页面级视图互斥的只读浏览视图 */
  let timeMachineOpen = $state(false);

  /** 侧栏高亮单点计算：弹层优先于内容页视图（健康/合并/时间机器是覆盖层，开着即当前项） */
  const activeId = $derived(
    healthOpen ? "health"
      : mergeOpen ? "dupCards"
      : timeMachineOpen ? "timemachine"
      : view
  );

  let settingsOpen = $state(false);
  let helpOpen = $state(false);
  let helpTab: "help" | "about" = $state("help");
  let changeAssistant: { entry: Entry } | null = $state(null);

  /** 移动端抽屉侧栏：打开状态 + 关闭函数 */
  let drawerOpen = $state(false);

  function closeDrawer() {
    drawerOpen = false;
  }

  /** 抽屉打开时锁定 body 滚动（overflow:hidden 仅在移动端媒体查询内生效），关闭后恢复 */
  $effect(() => {
    if (drawerOpen) {
      document.body.classList.add("nav-open");
    } else {
      document.body.classList.remove("nav-open");
    }
    // 卸载/重跑时清理：抽屉打开状态下卸载 MainView，body 残留 nav-open 会锁定滚动
    return () => document.body.classList.remove("nav-open");
  });

  onMount(() => void refresh());

  let unlistenBreach: (() => void) | undefined;
  onMount(() => {
    void listen<{ done: number; total: number }>("breach-progress", (e) => {
      if (breachChecking) breachProgress = e.payload;
    }).then((fn) => (unlistenBreach = fn));
    return () => unlistenBreach?.();
  });

  let vaultChangedTimer: ReturnType<typeof setTimeout> | undefined;
  let unlistenVaultChanged: (() => void) | undefined;
  onMount(() => {
    void listen("vault-changed", () => {
      clearTimeout(vaultChangedTimer);
      vaultChangedTimer = setTimeout(() => void refresh(), 300);
    }).then((fn) => (unlistenVaultChanged = fn));
    return () => {
      unlistenVaultChanged?.();
      clearTimeout(vaultChangedTimer);
    };
  });

  /** 分类排序：settings.categories 顺序优先，未配置的按字母序追加 */
  const sortedCategories = $derived.by(() => {
    const ordered = settings.categories.filter((c) => categories.includes(c));
    const rest = categories.filter((c) => !ordered.includes(c)).sort();
    return [...ordered, ...rest];
  });

  /** MainContent 键盘 Escape 需感知的侧栏级弹窗（设置/帮助/健康/合并/时间机器） */
  const viewModalsOpen = $derived(settingsOpen || helpOpen || healthOpen || mergeOpen || timeMachineOpen);

  let refreshTick = $state(0);

  /** 对给定数据执行当前客户端匹配，同步写 entries + hitMap（onSearchInput 与 refresh 共用）。
      修复：refresh() 若直接把 entries 重置为全部、却保留 query/hitMap，搜索期间任何
      一次数据变更（复制/收藏/删除/保存/合并/关闭设置）都会把列表打回全部、只残留高亮。 */
  function applySearch(data: SafeEntry[]): void {
    const { text } = parseSearchQuery(query);
    if (!text.trim()) {
      entries = data;
      hitMap = new Map();
      return;
    }
    const tokens = text.toLowerCase().split(/\s+/).filter(Boolean);
    const list: SafeEntry[] = [];
    const hits = new Map<string, EntryHit>();
    for (const e of data) {
      const hit = matchEntry(e, tokens, pinyinCache);
      if (hit) {
        list.push(e);
        hits.set(e.id, hit);
      }
    }
    entries = list;
    hitMap = hits;
  }

  async function refresh(): Promise<SafeEntry[]> {
    try {
      const fresh = await api.searchEntries("");
      allEntries = fresh;
      applySearch(fresh);
      reusedEntries = fresh;
    } catch { /* 后端搜索失败时保留现有条目 */ }
    try {
      dupGroupCount = await api.countDuplicateGroups();
    } catch { /* 失败时保留上次计数 */ }
    try {
      categories = await api.getCategories();
    } catch { /* 失败时保留上次分类 */ }
    try {
      health = await api.healthReport();
      petStore.syncHealth(health);
    } catch { /* 健康报告失败时保留上次结果 */ }
    try {
      trash = await api.trashList();
    } catch { /* 失败时保留上次垃圾箱 */ }
    if (!backupChecked) {
      backupChecked = true;
      try {
        backupBanner = await api.backupHint();
      } catch {
        backupBanner = false;
      }
    }
    refreshTick++;
    return allEntries;
  }

  /** 拼音缓存：以标题为 key，标题变更自动换 key 失效 */
  const pinyinCache = new Map<string, { full: string; initial: string; syl: string[] }>();
  /** 命中信息：entry id → 首个 token 命中（供 EntryCard 高亮）；空查询时为空 Map */
  let hitMap = $state(new Map<string, EntryHit>());

  /** 主搜索：同步客户端匹配（多词 AND + 拼音 + 模糊），不再走后端 searchEntries */
  function onSearchInput(value: string) {
    query = value;
    applySearch(allEntries);
  }

  /** 手动触发 HIBP 泄露检测（健康报告面板内按钮） */
  async function checkBreaches() {
    breachChecking = true;
    breachProgress = { done: 0, total: 0 };
    try {
      const [pwnedIds, skipped] = await api.checkBreaches();
      if (health) health.pwned = pwnedIds;
      petStore.syncHealth(health);
      if (pwnedIds.length === 0) { /* 无泄露 — 静默通过 */ }
      breachSkipped = skipped;
    } catch { /* network failure — 保留缓存结果 */ }
    breachChecking = false;
  }

  function healthTotal(): number {
    if (!health) return 0;
    return health.weak.length + health.reused.length + health.expired.length + health.similar.length + health.stale.length + health.pwned.length + health.insecure_http.length;
  }

  /** 健康报告入口：先回到 vault 内容页再开弹层（失败且无缓存时收起，不留在黑屏） */
  async function openHealth() {
    closeDrawer();
    view = "vault";
    healthOpen = true;
    try {
      const refreshedHealth = await api.healthReport();
      try { refreshedHealth.pwned = await api.getPwnedIds(); } catch { refreshedHealth.pwned = []; } // 只恢复上次结果，不自动检测
      health = refreshedHealth;
      petStore.syncHealth(health);
    } catch {
      if (!health) healthOpen = false;
    }
  }

  /** 内容页切换：清空弹层层的健康/合并/时间机器（与原侧栏按钮的全量布尔复位等价） */
  function setView(v: View) {
    closeDrawer();
    healthOpen = false;
    mergeOpen = false;
    timeMachineOpen = false;
    view = v;
  }

  /** 侧栏统一导航出口（Sidebar 所有点击都汇到 onNav）：foot/lock 弹层、安全工具弹层、内容页视图三分 */
  function onNav(id: string) {
    switch (id) {
      case "theme": onToggleTheme(); return;
      case "settings": closeDrawer(); settingsOpen = true; return;
      case "help": closeDrawer(); helpOpen = true; helpTab = "help"; return;
      case "lock": closeDrawer(); onLock(); return;
      case "health": void openHealth(); return;
      case "timemachine": closeDrawer(); timeMachineOpen = true; return;
      case "dupCards": closeDrawer(); mergeOpen = true; return;
      default:
        // vault / recent / trash / categories / stats / reused
        setView(id as View);
    }
  }

  function openChangeAssistant(e: Entry) {
    healthOpen = false;
    changeAssistant = { entry: e };
  }

  /** MainContent 键盘 Escape 关闭本组侧栏级视图：先弹层（settings/help/health/merge/timeMachine），
      链尾先关抽屉、再统一回 vault 内容页（内容页视图自身由 view 单值互斥，无需逐个关） */
  function onViewEscape() {
    if (settingsOpen) settingsOpen = false;
    else if (helpOpen) helpOpen = false;
    else if (healthOpen) healthOpen = false;
    else if (mergeOpen) mergeOpen = false;
    else if (timeMachineOpen) timeMachineOpen = false;
    // 抽屉分支置后:键盘快捷键(Ctrl+, / ?)可在抽屉未关时叠加打开设置/帮助(窄窗口 body.mobile 下抽屉与弹窗可并存,弹窗在上层),
    // Esc 须按视觉层级先关上层弹窗;仅抽屉打开时各弹窗标志皆 false,仍会走到这里关抽屉
    else if (drawerOpen) drawerOpen = false;
    else view = "vault";
  }
</script>

<div class="main">
  <button
    class="drawer-toggle"
    title="打开导航"
    aria-label="打开导航"
    onclick={() => (drawerOpen = true)}
  >
    <Icon name="menu" size={18} />
  </button>
  <Sidebar
    {activeId}
    open={drawerOpen}
    checking={breachChecking}
    themeIcon={resolveTheme(settings.appearance_mode !== "system" ? settings.appearance_mode : settings.theme) === "dark" ? "moon" : "sun"}
    counts={{
      health: healthTotal(),
      reused: health?.reused.length ?? 0,
      dupCards: dupGroupCount,
      trash: trash.length,
    }}
    {onNav}
    onClose={closeDrawer}
  />
  <MainContent
    {settings}
    {entries}
    {hitMap}
    {reusedEntries}
    {health}
    {trash}
    {categories}
    {sortedCategories}
    {viewModalsOpen}
    {breachSkipped}
    bind:backupBanner
    bind:query
    bind:category
    bind:healthFilter
    bind:view
    onrefresh={refresh}
    {onSearchInput}
    {onSettingsUpdated}
    onOpenSettings={() => (settingsOpen = true)}
    onOpenHelp={() => { helpOpen = true; helpTab = "help"; }}
    {onLock}
    {onViewEscape}
    openGeneratorFrom={openGeneratorFrom}
    bind:quickGeneratePassword
  />
  {#if drawerOpen}
    <div class="drawer-backdrop"></div>
  {/if}
</div>

{#if settingsOpen}
  <SettingsPanel
    {settings}
    onclose={() => { settingsOpen = false; refresh(); onSettingsUpdated(); }}
    onlock={onLock}
    {onAppearanceChange}
  />
{/if}
{#if helpOpen}
  <HelpAbout initialTab={helpTab} onclose={() => (helpOpen = false)} />
{/if}
{#if healthOpen && health}
  <HealthPanel
    report={health}
    refreshTick={refreshTick}
    rotationDays={settings.password_rotation_days}
    {breachChecking}
    {breachProgress}
    {breachSkipped}
    onCheckBreaches={() => void checkBreaches()}
    onclose={() => (healthOpen = false)}
    onAssistant={openChangeAssistant}
    onRegenerate={async (e: Entry) => {
      // 一键换新：生成 16 位混合密码并保存
      const pw = await api.generatePassword({ length: 16, useLower: true, useUpper: true, useDigits: true, useSymbols: true, excludeAmbiguous: false });
      await api.updateEntry({ ...e, password: pw });
      await refresh();
    }}
    onMerge={() => { mergeOpen = true; }}
  />
{/if}
{#if changeAssistant}
  <ChangePasswordAssistant
    entry={changeAssistant.entry}
    clipboardClearSeconds={settings.clipboard_clear_seconds}
    onclose={() => (changeAssistant = null)}
    ondone={() => {
      changeAssistant = null;
      void refresh();
    }}
  />
{/if}
{#if mergeOpen}
  <MergeDuplicates
    onclose={() => (mergeOpen = false)}
    onMerged={() => { void refresh(); }}
  />
{/if}
{#if timeMachineOpen}
  <!-- 恢复成功后端会广播 vault-changed，refresh 已由既有监听驱动；面板纯只读浏览 -->
  <TimeMachine onclose={() => (timeMachineOpen = false)} />
{/if}
