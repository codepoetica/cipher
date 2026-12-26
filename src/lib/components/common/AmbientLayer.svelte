<script lang="ts">
  import { onMount, onDestroy } from "svelte";
  import { petStore } from "$lib/pet/pet-store.svelte.ts";
import PetPanel from "$lib/components/pet/PetPanel.svelte";
import { pickIdleAction, canSignal, markSignal } from "$lib/behavior/behavior-scheduler";
import { MASCOT } from "$lib/pet/mascot-assets";
import type { Settings } from "$lib/types";
  /** 基座环境层（Vault Steel §11）：钢蓝氛围光斑 + 固定吉祥物。纯装饰。
      氛围参数由 :root 基座令牌（--skin-blob-*，现即基座值）驱动，深/亮主题各自覆盖。
      4.5 结构：.ambient（光斑，z 0）与 .mascot-layer（宠物，z 90）为兄弟层；
      宠物独立成层，避免被 .ambient 层叠上下文困住而被内容卡片遮挡。 */
  let { behaviorEnabled = true, settings, onOpenHealth, onOpenGenerator, onLock, onUnlock, onQuickGenerate }: {
    behaviorEnabled?: boolean;
    settings: Settings;
    onOpenHealth?: () => void;
    onOpenGenerator?: () => void;
    onLock?: () => void;
    onUnlock?: () => void;
    onQuickGenerate?: (password: string) => void;
  } = $props();

  // Behavior scheduler state
  let idleClass = $state<string | null>(null);
  let lastIdleAt = Date.now();
  let signalText = $state<string | null>(null);
  let signalTimer: ReturnType<typeof setTimeout> | undefined;
  let bubbleText = $state<string | null>(null);

  /** 4.5 点击宠物：加 .burst 触发「跳跃 + 星光」，0.6s 后移除；reflow 强制重放，可重复点击。
      reduced-motion 下由 CSS 降级为静态闪烁，本函数无需特判。 */
  let mascotLayer = $state<HTMLDivElement>();
  let burstTimer: ReturnType<typeof setTimeout> | undefined;
  function burst() {
    const el = mascotLayer;
    if (!el) return;
    el.classList.remove("burst");
    void el.offsetWidth; // 强制 reflow 重新触发 CSS 动画
    el.classList.add("burst");
    clearTimeout(burstTimer);
    burstTimer = setTimeout(() => el.classList.remove("burst"), 600);
  }

  /** 健康状态信号检测：弱密码 / 泄露 → 气泡提示 */
  $effect(() => {
    const h = petStore.health;
    if (!h) return;
    const today = new Date().toISOString().slice(0, 10);
    if (h.weak.length > 0 && canSignal("weak_detected", today)) {
      markSignal("weak_detected", today);
      bubbleText = `发现 ${h.weak.length} 条弱密码`;
      clearTimeout(signalTimer);
      signalTimer = setTimeout(() => { bubbleText = null; }, 4000);
    } else if (h.pwned.length > 0 && canSignal("pwned_detected", today)) {
      markSignal("pwned_detected", today);
      bubbleText = "有密码已泄露";
      clearTimeout(signalTimer);
      signalTimer = setTimeout(() => { bubbleText = null; }, 4000);
    }
  });

  /** 点击宠物：星光跳跃 + 开关面板 */
  function onPetClick() {
    burst();
    petStore.togglePanel();
  }

  onDestroy(() => {
    if (burstTimer) clearTimeout(burstTimer);
    if (signalTimer) clearTimeout(signalTimer);
  });

  /** 4.4 吉祥物鼠标视差：写入 --mascot-x/-y（translate 与 float 动画正交）。
      reduced-motion / 移动端不启用（mascot 本身也藏于移动端）。 */
  onMount(() => {
    const rm = window.matchMedia("(prefers-reduced-motion: reduce)");
    const mobile = document.body.classList.contains("mobile");
    if (rm.matches || mobile) return;
    const el = document.documentElement;
    let raf = 0;
    const onMove = (e: MouseEvent) => {
      if (raf) return;
      raf = requestAnimationFrame(() => {
        const cx = e.clientX / innerWidth - 0.5;
        const cy = e.clientY / innerHeight - 0.5;
        el.style.setProperty("--mascot-x", `${(cx * 14).toFixed(1)}px`);
        el.style.setProperty("--mascot-y", `${(cy * 10).toFixed(1)}px`);
        raf = 0;
      });
    };
    document.addEventListener("mousemove", onMove, { passive: true });
    return () => {
      document.removeEventListener("mousemove", onMove);
      if (raf) cancelAnimationFrame(raf);
      el.style.removeProperty("--mascot-x");
      el.style.removeProperty("--mascot-y");
    };
  });

  // Idle action tick: every 5s when behavior enabled
  $effect(() => {
    const interval = setInterval(() => {
      if (behaviorEnabled) {
        const action = pickIdleAction(idleClass, Date.now(), lastIdleAt, true);
        if (action) {
          idleClass = action;
          lastIdleAt = Date.now();
          setTimeout(() => { idleClass = null; }, 3000);
        }
      }
    }, 5000);
    return () => clearInterval(interval);
  });
</script>

<div class="ambient" aria-hidden="true">
  <div class="ambient-blob b1"></div>
  <div class="ambient-blob b2"></div>
  <div class="ambient-blob b3"></div>
</div>

<div
  class="mascot-layer"
  bind:this={mascotLayer}
  onclick={onPetClick}
  role="button"
  tabindex="0"
  aria-label="宠物快捷面板"
  onkeydown={(e) => {
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      onPetClick();
    }
  }}
>
  <div class="mascot {idleClass ?? ''}" aria-hidden="true">
    <img
      class="mascot-art"
      src={MASCOT.src}
      alt=""
      draggable="false"
    />
    <span class="mood-bubble" data-signal={signalText}>{signalText ? signalText : ""}</span>
    {#if bubbleText}
      <span class="bubble-text">{bubbleText}</span>
    {/if}
  </div>
  <!-- 点击星光环：.burst 时由 app.css 动画，--i/--dx/--dy 供每个 .sp 错峰外迸 -->
  <svg class="mascot-sparkles" viewBox="0 0 96 96" fill="none" xmlns="http://www.w3.org/2000/svg" aria-hidden="true">
    <circle class="sp" style="--i:0;--dx:0px;--dy:-26px" cx="48" cy="24" r="2" fill="#fff" />
    <circle class="sp" style="--i:1;--dx:20px;--dy:-18px" cx="68" cy="34" r="2" fill="#fff" />
    <circle class="sp" style="--i:2;--dx:22px;--dy:12px" cx="70" cy="58" r="2" fill="#fff" />
    <circle class="sp" style="--i:3;--dx:8px;--dy:26px" cx="56" cy="74" r="2" fill="#fff" />
    <circle class="sp" style="--i:4;--dx:-14px;--dy:24px" cx="40" cy="72" r="2" fill="#fff" />
    <circle class="sp" style="--i:5;--dx:-22px;--dy:4px" cx="26" cy="50" r="2" fill="#fff" />
  </svg>
</div>

{#if petStore.panelOpen}
  <PetPanel {settings} {onOpenHealth} {onOpenGenerator} {onLock} {onUnlock} {onQuickGenerate} />
{/if}
