<script lang="ts">
  import { onMount } from "svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { isMac } from "$lib/platform";
  import Logo from "$lib/components/common/Logo.svelte";
  import Icon from "$lib/components/common/Icon.svelte";

  let maximized = $state(false);

  onMount(() => {
    const win = getCurrentWindow();
    let unlisten: (() => void) | undefined;
    void win.isMaximized().then((m) => (maximized = m));
    // 最大化/还原会触发 resize 事件，据此刷新图标（maximize ↔ restore）
    void win
      .onResized(() => {
        void win.isMaximized().then((m) => (maximized = m));
      })
      .then((u) => (unlisten = u));
    return () => unlisten?.();
  });
</script>

<header class="titlebar" class:mac={isMac}>
  <div class="tb-brand" data-tauri-drag-region>
    <Logo size={26} showEn={false} />
  </div>
  <div class="tb-drag" data-tauri-drag-region aria-hidden="true"></div>
  {#if !isMac}
    <div class="tb-controls">
      <button class="tb-btn" title="最小化" aria-label="最小化" onclick={() => getCurrentWindow().minimize()}>
        <Icon name="minus" size={15} strokeWidth={1.4} />
      </button>
      <button class="tb-btn" title={maximized ? "还原" : "最大化"} aria-label={maximized ? "还原" : "最大化"} onclick={() => getCurrentWindow().toggleMaximize()}>
        {#if maximized}
          <Icon name="restore" size={15} strokeWidth={1.4} />
        {:else}
          <Icon name="maximize" size={15} strokeWidth={1.4} />
        {/if}
      </button>
      <button class="tb-btn tb-close" title="关闭" aria-label="关闭" onclick={() => getCurrentWindow().close()}>
        <Icon name="x" size={15} strokeWidth={1.4} />
      </button>
    </div>
  {/if}
</header>

<style>
  .titlebar {
    height: 40px;
    flex-shrink: 0;
    display: flex;
    align-items: stretch;
    background: color-mix(in srgb, var(--surface-solid) 92%, transparent);
    border-bottom: 1px solid var(--border);
    user-select: none;
  }
  .tb-brand {
    display: flex;
    align-items: center;
    padding: 0 12px;
    flex-shrink: 0;
  }
  /* 拖拽只认精确命中元素：装饰性 Logo 穿透，让 .tb-brand 承接 data-tauri-drag-region */
  .tb-brand :global(*) {
    pointer-events: none;
  }
  /* macOS 原生红绿灯让位 */
  .titlebar.mac .tb-brand {
    padding-left: 70px;
  }
  .tb-drag {
    flex: 1;
    min-width: 0;
  }
  .tb-controls {
    display: flex;
    align-items: stretch;
    flex-shrink: 0;
  }
  .tb-btn {
    width: 46px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    border-radius: 0;
    padding: 0;
    cursor: pointer;
  }
  .tb-btn:hover {
    background: var(--surface-hover);
    color: var(--text);
  }
  .tb-close:hover {
    background: var(--danger);
    color: #fff;
  }
  .tb-btn:active {
    transform: scale(0.92);
  }
</style>
