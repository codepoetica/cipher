<!-- Settings.svelte — 容器：左侧导航 + 右侧内容区 -->
<script lang="ts">
  import { prefersReducedMotion } from "svelte/motion";
  import { fade } from "svelte/transition";
  import type { Settings } from "$lib/types";
  import Icon from "$lib/components/common/Icon.svelte";
  import GlyphField from "$lib/components/common/GlyphField.svelte";
  import AppearancePanel from "./AppearancePanel.svelte";
  import GeneralPanel from "./GeneralPanel.svelte";
  import SecurityPanel from "./SecurityPanel.svelte";
  import DataPanel from "./DataPanel.svelte";
  import SystemPanel from "./SystemPanel.svelte";
  import AuditTimelinePanel from "./AuditTimelinePanel.svelte";

  let { settings, onclose, onlock, onAppearanceChange }: {
    settings: Settings;
    onclose: () => void;
    onlock: () => void;
    onAppearanceChange: (next: Settings) => Promise<void>;
  } = $props();

  /** 导航项：id 与内容区 {#if} 分支一一对应；mobile=false 的项在移动端导航隐藏 */
  const SECTIONS = [
    { id: "appearance", label: "外观", icon: "sun", mobile: true },
    { id: "general", label: "常规与行为", icon: "sliders", mobile: true },
    { id: "security", label: "安全", icon: "lock", mobile: true },
    { id: "data", label: "数据与备份", icon: "download", mobile: true },
    { id: "system", label: "系统", icon: "settings", mobile: false },
    { id: "audit", label: "审计", icon: "clock", mobile: true },
  ] as const;

  let active = $state("general");
  /** 移动端分类导航：默认收起，点 toggle 按钮开关，选导航项后收起（点遮罩关闭已禁用，Esc 关闭整个设置弹窗） */
  let mobileNavOpen = $state(false);

  function select(id: string) {
    active = id;
    mobileNavOpen = false;
  }
</script>

<div class="modal-backdrop" out:fade={{ duration: prefersReducedMotion.current ? 0 : 150 }}>
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="modal settings-modal" onclick={(e) => e.stopPropagation()}>
    <div class="modal-head settings-head">
      <GlyphField seed={67} />
      <div class="modal-eyebrow" aria-hidden="true">SETTINGS · 设置</div>
      <h2>设置</h2>
      <button class="btn-icon settings-nav-toggle" title="分类" aria-label="分类" onclick={() => (mobileNavOpen = !mobileNavOpen)}><Icon name="menu" size={15} /></button>
      <button class="btn-icon" title="关闭" aria-label="关闭" onclick={onclose}><Icon name="x" size={15} /></button>
    </div>
    <div class="settings-shell">
      <nav class="settings-nav" class:open={mobileNavOpen} aria-label="设置分类">
        {#each SECTIONS as s}
          <button
            class="settings-nav-item"
            class:active={active === s.id}
            class:nav-hidden-mobile={!s.mobile}
            aria-current={active === s.id ? "page" : undefined}
            onclick={() => select(s.id)}
          >
            <Icon name={s.icon} size={16} /> {s.label}
          </button>
        {/each}
        <div class="settings-nav-foot">
          <button class="btn-danger" onclick={onlock}>立即锁定</button>
          <button class="btn-ghost" onclick={onclose}>关闭</button>
        </div>
      </nav>
      {#if mobileNavOpen}
        <div class="settings-nav-backdrop"></div>
      {/if}
      <div class="settings-content">
        {#key active}
          <div in:fade={{ duration: prefersReducedMotion.current ? 0 : 180 }}>
            {#if active === "appearance"}
              <AppearancePanel {settings} {onAppearanceChange} />
            {:else if active === "general"}
              <GeneralPanel {settings} />
            {:else if active === "security"}
              <SecurityPanel {settings} />
            {:else if active === "data"}
              <DataPanel />
            {:else if active === "system"}
              <SystemPanel />
            {:else if active === "audit"}
              <AuditTimelinePanel />
            {/if}
          </div>
        {/key}
      </div>
    </div>
  </div>
</div>
