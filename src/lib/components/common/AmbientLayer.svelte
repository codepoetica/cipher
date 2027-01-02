<script lang="ts">
  import { petStore } from "$lib/pet/pet-store.svelte.ts";
  import PetPanel from "$lib/components/pet/PetPanel.svelte";
  import type { Settings } from "$lib/types";
  /** 基座环境层（Vault Steel §11）：钢蓝氛围光斑 + 盾牌健康徽章。纯装饰。
      氛围参数由 :root 基座令牌（--skin-blob-*，现即基座值）驱动，深/亮主题各自覆盖。
      4.5 结构：.ambient（光斑，z 0）与 .mascot-layer（徽章，z 40）为兄弟层；
      徽章独立成层，避免被 .ambient 层叠上下文困住而被内容卡片遮挡。
      2026-12-28：狐狸吉祥物替换为盾牌徽章——三态色环（pwned 红 > 健康项琥珀 > 全净绿），
      点击开关 PetPanel（面板内容不变）。 */
  let { settings, onOpenHealth, onOpenGenerator, onLockGeneratorOpen, onLock, onUnlock, onQuickGenerate }: {
    settings: Settings;
    onOpenHealth?: () => void;
    onOpenGenerator?: () => void;
    onLockGeneratorOpen?: () => void;
    onLock?: () => void;
    onUnlock?: () => void;
    onQuickGenerate?: (password: string) => void;
  } = $props();

  /** 徽章三态:pwned 最优先(红),其次任一健康项(琥珀),全净(绿)。
      数据源 petStore.health(MainView refresh 后同步),null 按绿处理。 */
  const badgeTone = $derived.by(() => {
    const h = petStore.health;
    if (!h) return "ok";
    if (h.pwned.length > 0) return "danger";
    if (h.weak.length > 0 || h.reused.length > 0 || h.expired.length > 0 || h.similar.length > 0 || h.stale.length > 0 || h.insecure_http.length > 0) return "warn";
    return "ok";
  });
  const TONE_COLOR: Record<string, string> = { ok: "var(--success)", warn: "var(--warn)", danger: "var(--danger)" };

  function onBadgeClick() { petStore.togglePanel(); }
</script>

<div class="ambient" aria-hidden="true">
  <div class="ambient-blob b1"></div>
  <div class="ambient-blob b2"></div>
  <div class="ambient-blob b3"></div>
</div>

<div
  class="mascot-layer badge"
  role="button"
  tabindex="0"
  aria-label="保险库健康状态,点击打开快捷面板"
  onclick={onBadgeClick}
  onkeydown={(e) => {
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      onBadgeClick();
    }
  }}
>
  <svg class="badge-svg" viewBox="0 0 48 48" style:--tone={TONE_COLOR[badgeTone]} aria-hidden="true">
    <circle class="badge-ring" cx="24" cy="24" r="21" fill="none" stroke="var(--tone)" stroke-width="2.5" />
    <path class="badge-shield" d="M24 10l10 5v9c0 7-4.5 12-10 14-5.5-2-10-7-10-14v-9z" fill="var(--surface-elevated)" stroke="var(--tone)" stroke-width="2" />
    <rect class="badge-lock" x="19" y="22" width="10" height="8" rx="1.5" fill="var(--tone)" />
    <path class="badge-lock-shackle" d="M21 22v-3a3 3 0 016 0v3" fill="none" stroke="var(--tone)" stroke-width="2" />
    {#if badgeTone !== "ok"}
      <circle class="badge-dot" cx="41" cy="7" r="4.5" fill="var(--tone)" />
    {/if}
  </svg>
</div>

{#if petStore.panelOpen}
  <PetPanel {settings} {onOpenHealth} {onOpenGenerator} {onLockGeneratorOpen} {onLock} {onUnlock} {onQuickGenerate} />
{/if}
