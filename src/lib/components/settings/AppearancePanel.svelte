<script lang="ts">
  import {
    APPEARANCE_MODES,
    createLatestOperationErrorController,
    selectAppearanceMode,
    type AppearanceMode,
  } from "$lib/appearance";
  import { isDesktop, isMac } from "$lib/platform";
  import { applyVibrancy } from "$lib/vibrancy";
  import Icon from "$lib/components/common/Icon.svelte";
  import type { Settings } from "$lib/types";

  let {
    settings,
    onAppearanceChange,
  }: {
    settings: Settings;
    onAppearanceChange: (next: Settings) => Promise<void>;
  } = $props();

  let error = $state("");
  const errorController = createLatestOperationErrorController({
    clear: () => { error = ""; },
    report: (cause) => { error = `外观保存失败：${String(cause)}`; },
  });

  async function commit(next: Settings): Promise<void> {
    await errorController.run(() => onAppearanceChange(next));
  }

  function chooseMode(mode: AppearanceMode): void {
    void commit(selectAppearanceMode(settings, mode));
  }

  async function toggleVibrancy(box: HTMLInputElement): Promise<void> {
    const next = box.checked;
    await errorController.run(async () => {
      if (!(await applyVibrancy(next))) {
        box.checked = !next; // 单向 checked 的 effect 依赖未变不重跑,失败须手动回滚
        throw new Error("窗口玻璃切换失败(仅 macOS 桌面可用)");
      }
      try {
        await onAppearanceChange({ ...settings, window_vibrancy: next });
      } catch (cause) {
        if (await applyVibrancy(!next)) {
          box.checked = !next; // 单向 checked 的 effect 依赖未变不重跑,持久化失败须手动回滚
        } // 回滚也失败则不动 checkbox,如实反映卡死的原生状态
        throw cause;
      }
    });
  }
</script>

<section class="appearance-panel" aria-labelledby="appearance-heading">
  <div class="set-title" id="appearance-heading">外观</div>

  <div class="appearance-cards" role="group" aria-label="明暗模式">
    {#each APPEARANCE_MODES as mode (mode)}
      {@const active = settings.appearance_mode === mode}
      <button
        type="button"
        class="appearance-card-btn"
        aria-pressed={active}
        class:active={active}
        onclick={() => chooseMode(mode)}
      >
        <span class="appearance-card-inner">
          <div class="appearance-thumb thumb-{mode}" aria-hidden="true">
            <span class="thumb-side"></span>
            <span class="thumb-bar"></span>
            <span class="thumb-card"></span>
            <span class="thumb-dot"></span>
          </div>
          <span class="appearance-card-foot">
            <span>{mode === "system" ? "跟随系统" : mode === "light" ? "亮色" : "深色"}</span>
            <span class="appearance-check" aria-hidden="true">
              {#if active}<Icon name="check" size={14} />{/if}
            </span>
          </span>
        </span>
      </button>
    {/each}
  </div>

  {#if isDesktop && isMac}
    <label class="check-row">
      <input
        type="checkbox"
        checked={settings.window_vibrancy}
        onchange={(e) => void toggleVibrancy(e.currentTarget)}
      />
      <span class="check-text">
        <span class="check-title">窗口玻璃（透出桌面）</span>
        <span class="check-desc">仅 macOS；关闭后恢复不透明窗口</span>
      </span>
    </label>
  {/if}

  {#if error}
    <p class="appearance-error" role="alert">{error}</p>
  {/if}
</section>
