<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { api } from "$lib/api";
  import { GateActions, gateErrorMessage, runProtectedAction } from "$lib/components/common/sensitive-action";
  import type { SafeEntry, PhishFinding } from "$lib/types";
  import Icon from "$lib/components/common/Icon.svelte";
  import { highlightSegments } from "$lib/highlight";
  import { siteMonogram } from "$lib/site-icons";
  import { writeClipboard } from "$lib/clipboard";
  import { entryTypeMeta, isLogin } from "$lib/entry-fields";
  import { ENTRY_TEMPLATES } from "$lib/entry-templates";

  let { entry, issues, selected, clearSeconds, onclick, onCopy, onEdit, onDelete, onFavorite, onDetail, onQrOpen, phish, onPhishOpen, onPhishCopy, hit, multi, checked, leaving, style, dupGroup, dupCount, dupHighlight, onDupBadge, onMoreOpenChange }: {
    entry: SafeEntry;
    issues: string[];
    selected: boolean;
    /** 剪贴板自动清除秒数（用于「已复制」状态重置） */
    clearSeconds: number;
    onclick: (ev: MouseEvent | KeyboardEvent) => void;
    onCopy: () => void | Promise<void>;
    onEdit: () => void;
    onDelete: () => void;
    onFavorite: () => void;
    onDetail?: () => void;
    /** 点击二维码图标：请求在 MainView 顶层弹出 TOTP 迁移二维码 */
    onQrOpen: () => void;
    phish?: PhishFinding;
    onPhishOpen?: (f: PhishFinding) => void;
    /** V43：复制密码前命中仿冒检测时上抛（父级弹确认） */
    onPhishCopy?: (f: PhishFinding) => void;
    /** 4.2 删除退场：父级删除该条时先播放缩退场再移除 */
    leaving?: boolean;
    /** 搜索命中信息（高亮 + 「为何命中」提示） */
    hit?: { field: string; query: string } | null;
    /** 多选模式：显示勾选框、隐藏行内操作按钮 */
    multi?: boolean;
    checked?: boolean;
    style?: string;
    /** 重复密码组号（health.reused 组索引；undefined = 不在重复组） */
    dupGroup?: number;
    /** 重复密码组内条目数（组大小；undefined = 不在重复组） */
    dupCount?: number;
    /** 同组高亮（MainContent 点击组徽章后置位） */
    dupHighlight?: boolean;
    /** 点击组徽章（MainContent 高亮同组/取消） */
    onDupBadge?: () => void;
    /** Task 4 修复轮：「更多」菜单开合上抛——MainContent 借此给该卡 v-item 抬 z-index
     *  （v-item 内联 translateY 强制 stacking context，卡内 z-index 出不去，必须在包装层抬） */
    onMoreOpenChange?: (open: boolean) => void;
  } = $props();

  let revealed = $state(false);
  let revealedAt = $state(0);
  let verifying = $state(false);
  let revealing = $state(false);
  /** 按需从后端拉取的明文密码（仅显示期间持有，隐藏即清空） */
  let revealedPassword = $state("");
  /** 「已复制」局部状态：仅本卡响应，不触发 213 卡片整体重渲染 */
  let copied = $state(false);
  /** 卡片边框闪光（复制反馈）：1.5s 后随 copied 一起复位 */
  let copyFlash = $state(false);
  let copyClearTimer: ReturnType<typeof setTimeout> | undefined;
  let copyFeedbackTimer: ReturnType<typeof setTimeout> | undefined;
  function flashCopied() {
    copied = true;
    copyFlash = true;
    clearTimeout(copyFeedbackTimer);
    copyFeedbackTimer = setTimeout(() => {
      copied = false;
      copyFlash = false;
    }, 1500);
  }
  /** 密码显示 10 秒后自动隐藏，缩短明文在前端内存中的驻留窗口 */
  let revealTimer: ReturnType<typeof setTimeout> | undefined;
  function autoHideReveal() {
    if (revealed) {
      revealed = false;
      revealedPassword = "";
    }
  }

  /** 非登录条目的类型化渲染元信息（登录/未知为 null，走既有渲染） */
  const meta = $derived(entryTypeMeta(entry));
  /** 审查 I-1：server/database/wifi 被 isLogin 降级成 favicon/首字母徽标。design doc
   *  「列表卡片/筛选 chips 共用同一映射」——note/card/identity 走 entryTypeMeta（线性 Icon 徽标，
   *  既有观感），这三类用模板推荐 Icon 字形（与筛选 chips 同名）；登录/未知保持字母简称/首字母。
   *  密码条不动：三类有 username/password，登录卡形态本就适配（meta 为 null 即走密码掩码条） */
  const TEMPLATE_ICONS: Record<string, string> = Object.fromEntries(ENTRY_TEMPLATES.map((t) => [t.type, t.icon]));
  const typeGlyph = $derived.by(() => {
    if (meta) return "";
    const t = entry.entry_type ?? "";
    // 登录/未知不走字形：""/login 保持字母简称/首字母（模板里 login 的 key 字形不用于卡片徽标）
    return t && t !== "login" && TEMPLATE_ICONS[t] ? TEMPLATE_ICONS[t] : "";
  });

  async function handleCopyMeta() {
    if (!meta || !meta.copyValue) return;
    flashCopied();
    clearTimeout(copyClearTimer);
    // 安全：卡号/姓名等敏感值在 clearSeconds 秒后自动清空剪贴板（与登录 copyPassword 语义一致）；0 秒不自动清除
    copyClearTimer = setTimeout(async () => {
      if (clearSeconds > 0) await writeClipboard("");
    }, clearSeconds * 1000);
    await writeClipboard(meta.copyValue);
    api.notifyCopied(meta.copyLabel, clearSeconds);
  }

  async function handleCopy() {
    flashCopied();
    // V43：先仿冒检测——命中疑似钓鱼域名则上抛确认，不直接复制
    const f = await api.phishCheck(entry.id).catch(() => null);
    if (f) { onPhishCopy?.(f); return; }
    try {
      // Task 3：生物验证失败走主密码回退确认（仅重试一次）
      await runProtectedAction(GateActions.copyPassword, (t) => api.copyPassword(entry.id, t));
      api.touchUsed(entry.id);
      gateError = "";
      api.notifyCopied("密码", clearSeconds);
    } catch (e) { showGateError(e); }
  }

  async function toggleReveal() {
    if (revealed) {
      revealed = false;
      // 隐藏即清空明文，缩短密码在前端内存中的驻留窗口
      revealedPassword = "";
      clearTimeout(revealTimer);
      return;
    }
    if (verifying || revealing) return;
    revealing = true;
    // P1：生物验证已下沉到后端 reveal_password（hello_confirm 开启时强制），
    // 前端不再预检，避免二次弹窗；验证失败后端返回 Err，此处经 showGateError 可见呈现
    try {
      const pw = await runProtectedAction(GateActions.revealPassword, (t) => api.revealPassword(entry.id, t));
      revealedPassword = pw;
      gateError = "";
      revealed = true;
      revealedAt = Date.now();
      clearTimeout(revealTimer);
      revealTimer = setTimeout(autoHideReveal, 10_000);
    } catch (e) { showGateError(e); }
    revealing = false;
  }

  let code = $state("");
  /** 是否尝试过加载 TOTP 验证码成功（SafeEntry 无 totp_secret，需探测） */
  let hasTotp = $state(false);
  let tick = $state(Date.now());
  let timer: ReturnType<typeof setInterval> | undefined;
  /** 5c 懒加载：卡片进视口才起 500ms TOTP 定时器 / 算 favicon，滚出视口停表清码 */
  let visible = $state(false);
  let el = $state<HTMLElement | null>(null);
  let observer: IntersectionObserver | undefined;

  function startTotp() {
    if (timer) return;
    void refreshCode();
    timer = setInterval(() => {
      tick = Date.now();
      if (Math.floor(tick / 1000) % 30 === 0) void refreshCode();
    }, 500);
  }
  function stopTotp() {
    clearInterval(timer);
    timer = undefined;
    code = "";
    hasTotp = false;
  }

  onMount(() => {
    const onPrivacyHide = () => {
      if (!verifying && !revealing && Date.now() - revealedAt > 500) {
        revealed = false;
        revealedPassword = "";
      }
    };
    window.addEventListener("privacy-hide", onPrivacyHide);
    // 非登录卡无 TOTP 定时器 / siteIcon，无需懒加载
    if (isLogin(entry) && el) {
      observer = new IntersectionObserver(
        ([e]) => {
          visible = e.isIntersecting;
          if (visible) startTotp();
          else stopTotp();
        },
        { threshold: 0 }
      );
      observer.observe(el);
    }
    return () => {
      observer?.disconnect();
      clearInterval(timer);
      clearTimeout(revealTimer);
      clearTimeout(copyFeedbackTimer);
      clearTimeout(keyExportTimer);
      clearTimeout(gateErrorTimer);
      window.removeEventListener("privacy-hide", onPrivacyHide);
      // 组件销毁时清零明文，防内存残留
      revealedPassword = "";
    };
  });

  async function refreshCode() {
    if (!isLogin(entry)) return;
    try {
      code = await api.getTotpCode(entry.id);
      hasTotp = true;
    } catch {
      code = "";
      hasTotp = false;
    }
  }

  async function copyTotp() {
    if (code) {
      await api.copyTotp(entry.id);
      api.notifyCopied("验证码", 30);
    }
  }

  async function copyUsername() {
    if (!entry.username) return;
    await api.copyUsername(entry.id);
    api.touchUsed(entry.id);
    api.notifyCopied("用户名", 30);
  }

  async function copyUrl() {
    if (!entry.url) return;
    await writeClipboard(entry.url);
    api.notifyCopied("网址", 30);
  }

  const remaining = $derived(30 - (Math.floor(tick / 1000) % 30));
  const pct = $derived((remaining / 30) * 100);

  /** 星标入口（Task 4 起收纳进「更多」菜单）：沿用既有 onFavorite 回调语义 */
  function handleFav() {
    onFavorite();
  }

  /** Task 4：低频动作收纳进「更多」菜单（编辑/详情/星标/垃圾箱），Escape 与外点皆收起 */
  let moreOpen = $state(false);
  let moreWrap: HTMLElement | null = null;
  function toggleMore(event: MouseEvent) {
    event.stopPropagation();
    moreOpen = !moreOpen;
  }
  function closeMore() {
    moreOpen = false;
  }
  /** 菜单项统一收尾：阻断行点击冒泡 → 执行既有回调 → 收起菜单 */
  function runMoreItem(event: MouseEvent, action: () => void) {
    event.stopPropagation();
    closeMore();
    action();
  }
  $effect(() => {
    if (!moreOpen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") moreOpen = false;
    };
    const onDocDown = (e: Event) => {
      if (!(moreWrap && e.target instanceof Node && moreWrap.contains(e.target))) moreOpen = false;
    };
    window.addEventListener("keydown", onKey);
    document.addEventListener("pointerdown", onDocDown);
    return () => {
      window.removeEventListener("keydown", onKey);
      document.removeEventListener("pointerdown", onDocDown);
    };
  });
  /** 开合上抛（修复轮 2：发射源头过滤）——只报真实开合：
   *  挂载首跑的 false、从未开过菜单的卡在卸载时的 false，一律不发。
   *  背景：虚拟滚动下相邻卡挂载/卸载是常态，若每张卡都发「心跳 false」，
   *  父级要么误清展开中菜单的持有权，要么被迫在 handler 里读自己的
   *  menuOpenId 做守卫——而那个读取发生在本 effect 追踪域内，会建立
   *  「子卡 effect ←→ 父级状态」交叉依赖反过来搅乱虚拟列表（已复现）。
   *  untrack 双保险：本卡开关重渲染时不把父级 handler 的读取纳入追踪。 */
  let menuNotified = false;
  $effect(() => {
    if (moreOpen) {
      menuNotified = true;
      untrack(() => onMoreOpenChange?.(true));
    } else if (menuNotified) {
      menuNotified = false;
      untrack(() => onMoreOpenChange?.(false));
    }
    return () => {
      if (menuNotified) {
        menuNotified = false;
        untrack(() => onMoreOpenChange?.(false));
      }
    };
  });
  /** Tab / 点击移出菜单区即收起，aria-expanded 同步复位 */
  function moreFocusOut(e: FocusEvent) {
    if (!(moreWrap && e.relatedTarget instanceof Node && moreWrap.contains(e.relatedTarget))) moreOpen = false;
  }

  function initial(e: SafeEntry): string {
    const t = e.title.trim();
    if (t) return t.charAt(0);
    try {
      return new URL(e.url).hostname.charAt(0).toUpperCase();
    } catch {
      return "?";
    }
  }

  /** 品牌字母简称（带缓存纯内存查询，即时渲染防图标跳变）；有类型字形徽标时不取 */
  const monogram = $derived(!typeGlyph && isLogin(entry) ? siteMonogram(entry.title, entry.url) : null);

  /** 5d 掩码常量：SafeEntry 不含密码明文/长度，固定长度展示（与列表既有观感一致） */
  const PASSWORD_MASK = "•".repeat(8);

  /** 密钥卡片（2026-08-28 密钥柜 Task 2）：指纹仅展示尾 8 位（SHA256 指纹切片；
   *  带口令未解析的占位文案原样展示），完整指纹只进 title 提示 */
  const keyMeta = $derived(entry.key ?? null);
  const keyFpTail = $derived.by(() => {
    const fp = keyMeta?.fingerprint ?? "";
    if (!fp) return "";
    return fp.startsWith("SHA256:") ? fp.slice(-8) : fp;
  });
  /** 导出反馈：成功 toast 与失败提示互斥（审查顺手修——失败不再静默）；
   *  唯一静默项是「已取消」（用户主动取消保存对话框，非失败） */
  let keyExported = $state(false);
  let keyExportError = $state("");
  let keyExportTimer: ReturnType<typeof setTimeout> | undefined;
  /** 门反馈:查看/复制密码取消或失败的可见提示(与 keyExportError 同模式,8s 自动清除) */
  let gateError = $state("");
  let gateErrorTimer: ReturnType<typeof setTimeout> | undefined;
  function showGateError(e: unknown) {
    gateError = gateErrorMessage(e) || "操作未完成";
    clearTimeout(gateErrorTimer);
    gateErrorTimer = setTimeout(() => (gateError = ""), 8_000);
  }
  async function exportPrivateKey() {
    keyExported = false;
    keyExportError = "";
    try {
      // 导出走 EXPORT_KEY_SECRET 门：生物验证失败回退主密码确认，仅重试一次
      await runProtectedAction(GateActions.exportKeySecret, (t) => api.keyExportPrivate(entry.id, t));
      keyExported = true;
      clearTimeout(keyExportTimer);
      keyExportTimer = setTimeout(() => (keyExported = false), 4000);
    } catch (e) {
      const msg = typeof e === "string" ? e : String(e);
      if (msg === "已取消") return; // 用户取消对话框：静默
      keyExportError = gateErrorMessage(msg) || "导出失败";
      clearTimeout(keyExportTimer);
      keyExportTimer = setTimeout(() => (keyExportError = ""), 4000);
    }
  }
  /** 公钥是公开材料：复制不设门（走既有剪贴板通道，与私钥导出严格区分） */
  async function copyPublicKey() {
    if (!keyMeta?.public_key) return;
    await writeClipboard(keyMeta.public_key);
    api.notifyCopied("公钥", 0);
  }

  async function openExternal(event: MouseEvent) {
    event.preventDefault();
    if (!entry.url) return;
    if (phish && onPhishOpen) {
      onPhishOpen(phish);
      return;
    }
    await openUrl(entry.url);
  }

  const hitQuery = $derived(hit ? hit.query.toLowerCase() : "");
  const hitField = $derived(hit ? hit.field : "");
  /** 标题/用户名的结构化高亮片段（文本插值渲染，杜绝 {@html}） */
  const titleSegs = $derived.by(() => {
    if (!hit || (hitField !== "title" && hitField !== "pinyin-title"))
      return [{ mark: false, text: entry.title }];
    return highlightSegments(entry.title, hitQuery);
  });
  const usernameSegs = $derived.by(() => {
    if (!hit || (hitField !== "username" && hitField !== "pinyin-username"))
      return [{ mark: false, text: entry.username }];
    return highlightSegments(entry.username, hitQuery);
  });
  /** 为何命中提示（拼音命中时说明） */
  const hitReason = $derived.by(() => {
    if (!hit) return "";
    if (hitField.startsWith("pinyin-")) return "拼音";
    if (hitField === "url") return "网址";
    if (hitField === "username") return "用户名";
    if (hitField === "notes") return "备注";
    if (hitField === "custom") return "自定义字段";
    if (hitField === "category") return "分类";
    return "标题";
  });
  const ISSUE_LABELS: Record<string, string> = {
    weak: "弱",
    reused: "重复",
    similar: "相似",
    stale: "冷门",
    expired: "到期",
    pwned: "泄露",
    phish: "仿冒",
  };
  const ISSUE_ICONS: Record<string, string> = {
    weak: "alert",
    reused: "repeat",
    similar: "link",
    stale: "snow",
    expired: "clock",
    pwned: "unlock",
    phish: "shield",
  };
  /** 合并健康与重复组标记：最多 2 枚 + `+n`；重复组 chip 本身可点击高亮同组，不再另放色点 */
  const issueChips = $derived.by(() => {
    const out: { key: string; kind: "dup" | "issue"; label: string; icon: string; cls: string; hint: string }[] = [];
    if (dupGroup !== undefined) {
      const hint = `同密码 ×${dupCount ?? 2} 条，点击高亮同组`;
      out.push({ key: "dup", kind: "dup", label: `重复 ×${dupCount ?? 2}`, icon: "repeat", cls: "reused", hint });
    }
    for (const i of issues) {
      if (dupGroup !== undefined && i === "reused") continue;
      if (i === "expired") {
        // 「到期」改述为真实未变更天数（spec ①）：总年龄而非超阈部分
        const days = Math.max(1, Math.floor(Date.now() / 1000 / 86_400) - Math.floor(entry.password_changed_at / 86_400));
        out.push({ key: "issue:expired", kind: "issue", label: `${days} 天`, icon: ISSUE_ICONS.expired ?? "clock", cls: "expired", hint: `密码已 ${days} 天未变更，超过提醒阈值` });
        continue;
      }
      out.push({ key: `issue:${i}`, kind: "issue", label: ISSUE_LABELS[i] ?? i, icon: ISSUE_ICONS[i] ?? "alert", cls: i, hint: ISSUE_LABELS[i] ?? i });
    }
    return out;
  });
</script>

<div class="entry-card" id={`entry-${entry.id}`} {style} style:--dup-c={dupGroup !== undefined ? `var(--dup-g${dupGroup % 6})` : undefined} bind:this={el} class:selected class:multi class:flash={copyFlash} class:leaving class:menu-open={moreOpen} class:dup-highlight={dupHighlight} role="button" tabindex="0" onclick={(e) => { if (e.target instanceof Element && e.target.closest("button, a, .entry-more-menu")) return; onclick(e); }} onkeydown={(e) => { if ((e.key === 'Enter' || e.key === ' ') && !(e.target instanceof HTMLElement && e.target.closest("button, a, .entry-more-menu"))) { e.preventDefault(); onclick(e); } }}>
  {#if multi}
    <span class="entry-check" class:checked={checked} aria-hidden="true"></span>
  {/if}
  <div class="icon-badge">
    {#if meta}
      <Icon name={meta.icon} size={20} />
    {:else if typeGlyph}
      <Icon name={typeGlyph} size={20} />
    {:else}
      {monogram ?? initial(entry)}
    {/if}
  </div>
  <div class="entry-main">
    <div class="entry-head">
      <div class="entry-title">
        {#each titleSegs as seg}
          {#if seg.mark}<mark>{seg.text}</mark>{:else}{seg.text}{/if}
        {/each}
      </div>
        <div class="head-ops">
          <!-- Task 4：次级快捷动作（打开网站/复制用户名）收进既有悬停 op-rail，键盘聚焦即显现 -->
          <span class="op-rail">
            {#if entry.url}
              <button
                class="btn-ghost btn-icon op-site"
                title="打开网站"
                aria-label="打开网站"
                onclick={(e) => { e.stopPropagation(); void openExternal(e); }}
              >
                <Icon name="maximize" size={13} />
              </button>
            {/if}
            {#if entry.username}
              <button
                class="btn-ghost btn-icon"
                title="复制用户名"
                aria-label="复制用户名"
                onclick={(e) => { e.stopPropagation(); void copyUsername(); }}
              >
                <Icon name="copy" size={13} />
              </button>
            {/if}
          </span>
          <!-- 低频动作收纳进「更多」菜单；始终可见、aria-expanded 同步。
               用 div 包裹（内含 div 菜单层，span>div 非法嵌套） -->
          <div class="more-wrap" bind:this={moreWrap} onfocusout={moreFocusOut}>
            <button
              class="btn-ghost btn-icon op-more"
              title="更多操作"
              aria-label="更多操作"
              aria-expanded={moreOpen}
              onclick={toggleMore}
            >
              <Icon name="more" size={16} />
            </button>
            {#if moreOpen}
              <div class="entry-more-menu">
                <button type="button" onclick={(e) => runMoreItem(e, onEdit)}>编辑</button>
                {#if onDetail}
                  <button type="button" onclick={(e) => runMoreItem(e, onDetail)}>详情</button>
                {/if}
                <button type="button" onclick={(e) => runMoreItem(e, handleFav)}>
                  {entry.favorite ? "取消星标" : "星标（置顶优先）"}
                </button>
                <button type="button" class="danger" onclick={(e) => runMoreItem(e, onDelete)}>
                  移入垃圾箱
                </button>
              </div>
            {/if}
          </div>
        </div>
    </div>
    <div class="entry-meta">
      <span class="meta-ids">
        {#if entry.username}
          <span class="meta-user">
            {#each usernameSegs as seg}
              {#if seg.mark}<mark>{seg.text}</mark>{:else}{seg.text}{/if}
            {/each}
          </span>
          <!-- Task 4：用户名复制上收进 head 的 op-rail，meta 行不再放第二个「复制用户名」按钮 -->
        {/if}
        {#if entry.url}
          {#if entry.username}<span class="meta-dot">·</span>{/if}
          <a class="entry-url" href={entry.url} onclick={openExternal}>{entry.url}</a>
          <button
            class="btn-ghost btn-icon meta-copy"
            title="复制网址"
            aria-label="复制网址"
            onclick={(e) => { e.stopPropagation(); void copyUrl(); }}
          >
            <Icon name="copy" size={11} />
          </button>
        {/if}
      </span>
    </div>
    {#if issueChips.length || entry.categories.length || hit || (entry.custom_fields && entry.custom_fields.length > 0)}
      <div class="ec-badges">
        <span class="meta-flags">
          {#each issueChips.slice(0, 2) as chip (chip.key)}
            {#if chip.kind === "dup"}
              <button
                type="button"
                class="issue-badge dup-count-badge {chip.cls}"
                title={chip.hint}
                aria-label={chip.hint}
                onclick={(e) => { e.stopPropagation(); onDupBadge?.(); }}
              ><Icon name={chip.icon} size={11} /> {chip.label}</button>
            {:else}
              <span class="issue-badge {chip.cls}" title={chip.hint}><Icon name={chip.icon} size={11} /> {chip.label}</span>
            {/if}
          {/each}
          {#if issueChips.length > 2}
            <!-- chip 溢出：+n 徽章承接其余标记（title 全量提示，单击卡片打开详情） -->
            <span class="more-badge" title={issueChips.slice(2).map((c) => c.hint).join(" · ")}>+{issueChips.length - 2}</span>
          {/if}
          {#each entry.categories as c}<span class="meta-chip">{c}</span>{/each}
          {#if hit}<span class="meta-chip hit-chip">命中：{hitReason}</span>{/if}
        </span>
        {#if entry.custom_fields && entry.custom_fields.length > 0}
          <span class="cf-inline" title={`${entry.custom_fields.length} 个自定义字段`}><Icon name="file-text" size={11} /> {entry.custom_fields.length} 项自定义</span>
        {/if}
      </div>
    {/if}
    <div class="entry-cred">
      {#if meta}
        <div class="secret-strip">
          <span class="dots mono">{meta.primary}</span>
        </div>
        {#if !multi && meta.copyValue}
          <button class="copy-btn" class:copy-ok={copied} onclick={() => void handleCopyMeta()}>
            <Icon name={copied ? "check" : "copy"} size={13} />
            <span>{copied ? "已复制" : meta.copyLabel}</span>
          </button>
        {/if}
      {:else}
        <div class="secret-strip">
          <span class="dots">{revealed ? revealedPassword : PASSWORD_MASK}</span>
          <button
            class="btn-ghost btn-icon strip-eye"
            title={revealed ? "隐藏密码" : "显示密码"}
            aria-label={revealed ? "隐藏密码" : "显示密码"}
            onclick={() => void toggleReveal()}
          >
            <Icon name={revealed ? "eye-off" : "eye"} size={13} />
          </button>
        </div>
        {#if !multi}
          <button class="copy-btn" class:copy-ok={copied} onclick={handleCopy}>
            <Icon name={copied ? "check" : "copy"} size={13} />
            <span>{copied ? "已复制" : "复制密码"}</span>
          </button>
        {/if}
      {/if}
    </div>
    {#if keyMeta}
      <!-- 密钥卡片行：算法徽标 + 指纹尾 8 位 + 注释；导出私钥（门控）/ 复制公钥（无门）。
           无 reveal 式明文查看——私钥唯一明文出口是导出落盘 -->
      <div class="key-row">
        <span class="key-badge" title={keyMeta.fingerprint || undefined}>{keyMeta.algo || keyMeta.format}</span>
        {#if keyFpTail}<span class="key-fp mono">{keyFpTail}</span>{/if}
        {#if keyMeta.comment}<span class="key-comment">{keyMeta.comment}</span>{/if}
        <span class="key-ops">
          {#if keyMeta.public_key}
            <button
              class="btn-ghost btn-icon"
              title="复制公钥"
              aria-label="复制公钥"
              onclick={(e) => { e.stopPropagation(); void copyPublicKey(); }}
            >
              <Icon name="copy" size={12} />
            </button>
          {/if}
          <button
            class="copy-btn"
            class:copy-ok={keyExported}
            onclick={(e) => { e.stopPropagation(); void exportPrivateKey(); }}
          >
            <Icon name={keyExported ? "check" : "download"} size={13} />
            <span>{keyExported ? "已导出" : "导出私钥"}</span>
          </button>
        </span>
      </div>
      {#if keyExported}<p class="key-toast" role="status">私钥已导出</p>{/if}
      {#if keyExportError}<p class="key-toast key-toast-error" role="alert">{keyExportError}</p>{/if}
    {/if}
    {#if gateError}<p class="key-toast key-toast-error" role="alert">{gateError}</p>{/if}
    {#if hasTotp}
      <div class="totp-row">
        <span class="totp-code">{code || "······"}</span>
        <div class="totp-bar"><div class="totp-fill" style:width={`${pct}%`}></div></div>
        <button class="btn-ghost btn-icon" title="复制验证码" aria-label="复制验证码" onclick={copyTotp}>
          <Icon name="copy" size={12} />
        </button>
        <button class="btn-ghost btn-icon" title="导出 otpauth 二维码（扫码迁移）" aria-label="导出 otpauth 二维码（扫码迁移）" onclick={onQrOpen}>
          <Icon name="qr" size={12} />
        </button>
      </div>
    {/if}
  </div>
</div>
