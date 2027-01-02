<script lang="ts">
  import { onMount } from "svelte";
  import { fade } from "svelte/transition";
  import { prefersReducedMotion } from "svelte/motion";
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { api } from "$lib/api";
  import { GateActions, gateErrorMessage, runProtectedAction } from "$lib/components/common/sensitive-action";
  import { applyTheme } from "$lib/theme";
  import {
    createAppearanceChangeController,
    createSystemAppearanceWatcher,
    needsSystemAppearance,
    resolveAppearance,
    toggleAppearanceLightDark,
    type SystemMode,
  } from "$lib/appearance";
  import type { Settings } from "$lib/types";
  import AmbientLayer from "$lib/components/common/AmbientLayer.svelte";
  import GlyphField from "$lib/components/common/GlyphField.svelte";
  import Unlock from "$lib/components/Unlock.svelte";
  import MainView from "$lib/components/MainView.svelte";
  import Onboarding from "$lib/components/Onboarding.svelte";
  import QuickPanel from "$lib/components/quickpanel/QuickPanel.svelte";
  import PasswordGenerator from "$lib/components/settings/PasswordGenerator.svelte";
  import "../app.css";
  import { setupMobileClass } from "$lib/mobile";
  import { isDesktop, isMac, isWindows } from "$lib/platform";
  import { applyVibrancy } from "$lib/vibrancy";
  import TitleBar from "$lib/components/TitleBar.svelte";

  let unlocked = $state(false);
  let showOnboarding = $state(false);
  let quickOpen = $state(false);
  let manualLock = $state(false);
  let petHealthTick = $state(0);
  let petGeneratorTick = $state(0);
  let quickGeneratePassword = $state<string | null>(null);
  /** 锁定态密码生成器弹窗（spec ②）：生成是纯本地算法，不解锁也可用 */
  let lockGeneratorOpen = $state(false);
  // 终审修复：弹窗随 !unlocked 卸载时不清标记会在下次锁定复活幽灵弹窗——解锁即复位
  $effect(() => { if (unlocked) lockGeneratorOpen = false; });
  let pageDisposed = false;

  function privacyBlurred() {
    if (!settings.privacy_blur) return;
    window.dispatchEvent(new CustomEvent("privacy-hide"));
  }

  let settings: Settings = $state({
    theme: "system",
    auto_lock_minutes: 5,
    clipboard_clear_seconds: 30,
    categories: [],
    password_rotation_days: 90,
    compact_list: false,
    hello_confirm: false,
    mfa_enabled: false,
    privacy_blur: false,
    proxy_url: "",
    capture_protect: true,
    clipboard_protect: false,
    blur_lock_seconds: 30,
    appearance_mode: "system",
    window_vibrancy: false,
    game_behavior: true,
  });
  let lastActivity = Date.now();
  let timer: ReturnType<typeof setInterval> | undefined;
  let blurTimer: ReturnType<typeof setTimeout> | undefined;

  function poke() {
    lastActivity = Date.now();
  }

  let mobileCleanup: (() => void) | undefined;

  let appearanceMedia: MediaQueryList | undefined;

  function media(): MediaQueryList {
    appearanceMedia ??= window.matchMedia("(prefers-color-scheme: dark)");
    return appearanceMedia;
  }

  function currentSystemMode(): SystemMode {
    return media().matches ? "dark" : "light";
  }

  function applyResolvedAppearance(value: Settings): void {
    const resolved = resolveAppearance(value, currentSystemMode());
    applyTheme(resolved.resolvedMode);
  }

  const appearanceWatcher = createSystemAppearanceWatcher<Settings>({
    needsSystem: needsSystemAppearance,
    current: () => settings,
    apply: applyResolvedAppearance,
    subscribe: (listener) => {
      const query = media();
      query.addEventListener("change", listener);
      return () => query.removeEventListener("change", listener);
    },
  });

  function applySettingsAppearance(value: Settings): void {
    appearanceWatcher.apply(value);
  }

  let pulseTimer: ReturnType<typeof setTimeout> | undefined;
  function pulseSwitch() {
    document.documentElement.classList.add("theme-pulse");
    clearTimeout(pulseTimer);
    pulseTimer = setTimeout(() => document.documentElement.classList.remove("theme-pulse"), 180);
  }

  const appearanceChanges = createAppearanceChangeController<Settings>({
    current: () => settings,
    update: (value) => { settings = value; },
    apply: applySettingsAppearance,
    // Task 3（审查 F-I2）：主题切换持久化同为用户触发的 settings 写路径——
    // 罕见降级方向命中 settings_security 门时给回退确认；console 只留剥前缀后的业务信息
    persist: (value) => runProtectedAction(GateActions.settingsSecurity, (t) => api.setSettings(value, t)),
  });

  function replaceSettingsAppearance(value: Settings): void {
    appearanceChanges.invalidate();
    settings = value;
    applySettingsAppearance(value);
    // 窗口玻璃(spec 2026-09-13 §3.4):启动/解锁/刷新三路共用此落点;
    // applyVibrancy 内部已 catch,永不 reject;启动路径失败只留日志,不回弹 UI
    void applyVibrancy(value.window_vibrancy);
  }

  async function changeAppearance(next: Settings): Promise<void> {
    pulseSwitch();
    await appearanceChanges.change(next);
  }

  function toggleThemeBtn(): void {
    void changeAppearance(toggleAppearanceLightDark(settings, currentSystemMode()))
      .catch((error) => console.error("Failed to change appearance", gateErrorMessage(error)));
  }

  let unlistenQuick: (() => void) | undefined;
  let unlistenFocus: (() => void) | undefined;
  let rippleCleanup: (() => void) | undefined;

  /** 按钮涟漪（motion/holistic 启用） */
  function setupRipple() {
    rippleCleanup?.();
    const handler = (e: PointerEvent) => {
      const target = (e.target as HTMLElement).closest("button");
      if (!target) return;
      const rect = target.getBoundingClientRect();
      target.style.setProperty("--ripple-x", `${e.clientX - rect.left}px`);
      target.style.setProperty("--ripple-y", `${e.clientY - rect.top}px`);
    };
    document.addEventListener("pointerdown", handler);
    rippleCleanup = () => document.removeEventListener("pointerdown", handler);
  }

  onMount(() => {
    pageDisposed = false;
    // 移除冷启动静态启动画面：SvelteKit mount 不会清空目标容器，需显式移除
    document.getElementById("boot-splash")?.remove();
    mobileCleanup = setupMobileClass();
    setupRipple();
    void listen("quick-panel-toggle", () => {
      quickOpen = true;
    }).then((fn) => (unlistenQuick = fn));
    void getCurrentWindow().onFocusChanged(({ payload: focused }) => {
      if (!focused) {
        privacyBlurred();
        if (settings.blur_lock_seconds > 0) {
          blurTimer = setTimeout(async () => {
            await api.lock();
            unlocked = false;
            manualLock = true;
          }, settings.blur_lock_seconds * 1000);
        }
      } else {
        clearTimeout(blurTimer);
      }
    }).then((fn) => (unlistenFocus = fn));
    document.addEventListener("visibilitychange", onVisibilityChange);
    return () => {
      pageDisposed = true;
      unlistenQuick?.();
      unlistenFocus?.();
      clearTimeout(blurTimer);
      document.removeEventListener("visibilitychange", onVisibilityChange);
      mobileCleanup?.();
      rippleCleanup?.();
    };
  });

  function onVisibilityChange() {
    if (document.hidden) privacyBlurred();
  }

  onMount(() => {
    void (async () => {
      const loaded = await api.getSettings();
      if (pageDisposed) return;
      replaceSettingsAppearance(loaded);
      timer = setInterval(async () => {
        if (
          unlocked &&
          settings.auto_lock_minutes > 0 &&
          Date.now() - lastActivity > settings.auto_lock_minutes * 60_000
        ) {
          await api.lock();
          unlocked = false;
          manualLock = true;
        }
      }, 30_000);
    })();
    return () => {
      pageDisposed = true;
      clearInterval(timer);
      appearanceChanges.dispose();
      appearanceWatcher.dispose();
    };
  });

  async function onUnlocked() {
    // 先切换界面，再异步刷新设置——设置加载失败/缓慢不应阻塞解锁体验
    unlocked = true;
    manualLock = false;
    try {
      const loaded = await api.getSettings();
      if (pageDisposed) return;
      replaceSettingsAppearance(loaded);
    } catch {
      // 保持默认设置，不阻塞进入主界面
    }
    // 首次使用展示三步引导（本地标记，仅一次）
    try {
      if (!localStorage.getItem("cipher.onboarding.v1")) showOnboarding = true;
    } catch {
      // 忽略
    }
  }

  async function onLock() {
    await api.lock();
    unlocked = false;
    manualLock = true;
  }

  async function refreshSettings() {
    const loaded = await api.getSettings();
    if (pageDisposed) return;
    replaceSettingsAppearance(loaded);
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<main class="app-shell" class:desktop={isDesktop} onmousemove={poke} onkeydown={poke} onclick={poke}>
  <!-- 全局画布字形层（背景融入小篆）：排除链成员，z0；解锁场景不透明底自行覆盖 -->
  <div class="app-glyph-layer" aria-hidden="true"><GlyphField seed={97} density={0.35} /></div>
  <AmbientLayer {settings} onOpenHealth={() => { petHealthTick += 1; }} onOpenGenerator={() => { setTimeout(() => { petGeneratorTick += 1; }, 0); }} onLockGeneratorOpen={() => { lockGeneratorOpen = true; }} onLock={onLock} onUnlock={() => { unlocked = true; manualLock = false; }} onQuickGenerate={(pw) => { unlocked = true; manualLock = false; setTimeout(() => { quickGeneratePassword = pw; }, 0); }} />
  {#if isDesktop && (isMac || isWindows)}
    <TitleBar />
  {/if}
  {#if unlocked}
    <div in:fade={{ duration: prefersReducedMotion.current ? 0 : 220 }} class:content-slot={isDesktop}>
      <MainView
        {settings}
        {onLock}
        onAppearanceChange={changeAppearance}
        onToggleTheme={toggleThemeBtn}
        onSettingsUpdated={refreshSettings}
        openHealthFromPet={petHealthTick}
        openGeneratorFrom={petGeneratorTick}
        bind:quickGeneratePassword
      />
    </div>
  {:else}
    <div in:fade={{ duration: prefersReducedMotion.current ? 0 : 220 }} class:content-slot={isDesktop}>
      <Unlock {onUnlocked} {manualLock} onOpenGenerator={() => { lockGeneratorOpen = true; }} />
    </div>
  {/if}
  {#if showOnboarding}
    <Onboarding onclose={() => (showOnboarding = false)} />
  {/if}
  {#if quickOpen}
    <QuickPanel
      locked={!unlocked}
      clipboardSeconds={settings.clipboard_clear_seconds}
      onclose={() => (quickOpen = false)}
    />
  {/if}
  {#if !unlocked && lockGeneratorOpen}
    <PasswordGenerator
      onclose={() => (lockGeneratorOpen = false)}
      onuse={(pw) => { lockGeneratorOpen = false; quickGeneratePassword = pw; }}
      clearSeconds={settings.clipboard_clear_seconds}
    />
  {/if}
</main>
<svelte:window onkeydown={(e) => { if (lockGeneratorOpen && e.key === "Escape") lockGeneratorOpen = false; }} />
