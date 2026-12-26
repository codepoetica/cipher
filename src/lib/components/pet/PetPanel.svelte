<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "$lib/api";
  import { petStore } from "$lib/pet/pet-store.svelte.ts";
  import { writeClipboard } from "$lib/clipboard";
  import type { Settings } from "$lib/types";

  let { settings, onOpenHealth, onOpenGenerator, onLock, onUnlock, onQuickGenerate }: {
    settings: Settings;
    onOpenHealth?: () => void;
    onOpenGenerator?: () => void;
    onLock?: () => void;
    onUnlock?: () => void;
    onQuickGenerate?: (password: string) => void;
  } = $props();

  let msg = $state("");

  const healthLine = $derived.by(() => {
    const h = petStore.health;
    if (!h) return "正在体检…";
    if (h.weak.length > 0) return `${h.score} 分 · ${h.weak.length} 条弱密码待修复`;
    if (h.pwned.length > 0) return `${h.score} 分 · ${h.pwned.length} 条密码已泄露`;
    if (h.reused.length >= 3) return `${h.score} 分 · ${h.reused.length} 组密码复用`;
    if (h.score < 50) return `${h.score} 分 · 健康分偏低`;
    return `${h.score} 分 · 一切安好`;
  });

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape") petStore.closePanel();
  }
  onMount(() => {
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  /** 门控：hello_confirm 开 → 生物验证；关 → 检查是否已解锁 */
  async function requireAuth(operation: string): Promise<boolean> {
    if (settings.hello_confirm) {
      try {
        await api.helloVerify(`使用${operation}`);
        return true;
      } catch {
        return false;
      }
    }
    const unlocked = await api.isUnlocked();
    if (!unlocked) {
      msg = "请先解锁保险库";
      return false;
    }
    return true;
  }

  async function openGenerator() {
    if (!(await requireAuth("密码生成器"))) return;
    onUnlock?.();
    onOpenGenerator?.();
    petStore.closePanel();
  }

  async function quickGenerate() {
    if (!(await requireAuth("快速生成密码"))) return;
    onUnlock?.();
    try {
      const pw = await api.generatePassword({
        length: 16, useLower: true, useUpper: true,
        useDigits: true, useSymbols: true, excludeAmbiguous: false,
      });
      await writeClipboard(pw);
      api.notifyCopied("新密码", settings.clipboard_clear_seconds);
      onQuickGenerate?.(pw);
      msg = "";
    } catch (err) {
      msg = `生成失败：${String(err)}`;
    }
    petStore.closePanel();
  }

  async function lockVault() {
    onLock?.();
    petStore.closePanel();
  }
</script>

<div class="pet-panel-backdrop"></div>
<div class="pet-panel">
  <button class="health-line" type="button" onclick={() => { onOpenHealth?.(); petStore.closePanel(); }}>
    {healthLine}
  </button>
  <div class="actions">
    <button class="btn-secondary" type="button" onclick={openGenerator}>
      密码生成器
    </button>
    <button class="btn-secondary" type="button" onclick={quickGenerate}>
      快速生成密码
    </button>
    <button class="btn-primary lock-btn" type="button" onclick={lockVault}>
      锁定保险库
    </button>
  </div>
  {#if msg}
    <p class="msg">{msg}</p>
  {/if}
</div>

<style>
  .lock-btn { color: var(--danger, #e74c3c); }
</style>