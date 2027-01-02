<script lang="ts">
  import { onDestroy } from "svelte";
  import { api } from "$lib/api";
  import Icon from "$lib/components/common/Icon.svelte";
  import GlyphField from "$lib/components/common/GlyphField.svelte";
  import StrengthMeter from "$lib/components/common/StrengthMeter.svelte";
  import { writeClipboard } from "$lib/clipboard";
  import { prefersReducedMotion } from "svelte/motion";
  import { fade } from "svelte/transition";

  let { onclose, onuse, clearSeconds = 30 }: { onclose: () => void; onuse: (p: string) => void; clearSeconds?: number } = $props();
  let clearTimer: ReturnType<typeof setTimeout> | undefined;
  let copiedTimer: ReturnType<typeof setTimeout> | undefined;

  let mode: "random" | "phrase" = $state("random");
  let length = $state(16);
  let useLower = $state(true);
  let useUpper = $state(true);
  let useDigits = $state(true);
  let useSymbols = $state(true);
  let excludeAmbiguous = $state(false);
  let words = $state(4);
  let password = $state("");
  let regenNonce = $state(0);
  let copied = $state(false);

  onDestroy(() => {
    clearTimeout(clearTimer);
    clearTimeout(copiedTimer);
  });

  // 任一参数变化或手动「重新生成」（regenNonce 递增）即时重新生成；序号丢弃过期结果，防快速切换乱序
  let genSeq = 0;
  $effect(() => {
    const nonce = regenNonce;
    void nonce;
    const seq = ++genSeq;
    const p =
      mode === "random"
        ? api.generatePassword({ length, useLower, useUpper, useDigits, useSymbols, excludeAmbiguous })
        : api.generatePassphrase(words);
    void p.then((v) => {
      if (seq === genSeq) password = v;
    });
  });

  async function copy() {
    await writeClipboard(password);
    copied = true;
    clearTimeout(copiedTimer);
    copiedTimer = setTimeout(() => (copied = false), 1000);
    clearTimeout(clearTimer);
    if (clearSeconds > 0) {
      clearTimer = setTimeout(async () => { await writeClipboard(""); }, clearSeconds * 1000);
    }
    api.notifyCopied("新密码", clearSeconds);
  }
</script>

<div class="modal-backdrop" out:fade={{ duration: prefersReducedMotion.current ? 0 : 150 }}>
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="modal generator-modal" onclick={(e) => e.stopPropagation()}>
    <GlyphField seed={59} />
    <div class="modal-head">
      <h2>密码生成器</h2>
      <button class="btn-icon" type="button" title="关闭" aria-label="关闭" onclick={onclose}><Icon name="x" size={15} /></button>
    </div>
    <div class="row mode-row" role="group" aria-label="生成模式">
      <button type="button" class="btn-secondary" class:active={mode === "random"} onclick={() => (mode = "random")}>随机字符</button>
      <button type="button" class="btn-secondary" class:active={mode === "phrase"} onclick={() => (mode = "phrase")}>可读短语</button>
    </div>
    {#if mode === "random"}
      <div class="len-row">
        <label for="gen-length" class="len-label">长度</label>
        <input id="gen-length" class="len-range" type="range" min="4" max="64" bind:value={length} aria-label="长度滑杆" />
        <input class="len-num" type="number" inputmode="numeric" min="4" max="64" bind:value={length} aria-label="密码长度" />
      </div>
      <div class="charset-grid">
        <label><input type="checkbox" bind:checked={useLower} /> 小写字母</label>
        <label><input type="checkbox" bind:checked={useUpper} /> 大写字母</label>
        <label><input type="checkbox" bind:checked={useDigits} /> 数字</label>
        <label><input type="checkbox" bind:checked={useSymbols} /> 符号</label>
        <label class="wide"><input type="checkbox" bind:checked={excludeAmbiguous} /> 排除易混淆字符（I l 1 O 0）</label>
      </div>
    {:else}
      <div class="len-row">
        <label for="gen-words" class="len-label">词数</label>
        <input id="gen-words" class="len-range" type="range" min="2" max="10" bind:value={words} aria-label="词数滑杆" />
        <input class="len-num" type="number" inputmode="numeric" min="2" max="10" bind:value={words} aria-label="单词数" />
      </div>
      <span class="hint">短语由常见英文单词组成，比随机串更好记（4 词 ≈ 32 bits 熵，6 词 ≈ 48 bits）</span>
    {/if}
    {#if password}
      <div class="result" aria-live="polite">{password}</div>
      <StrengthMeter value={password} />
      <div class="row gen-actions">
        <button class="btn-secondary" type="button" onclick={() => (regenNonce += 1)}><Icon name="rotate-ccw" size={14} /> 重新生成</button>
        <button class="btn-primary" type="button" onclick={copy}><Icon name={copied ? "check" : "copy"} size={14} /> {copied ? "已复制" : "复制"}</button>
        <button class="btn-secondary" type="button" onclick={() => onuse(password)}><Icon name="plus" size={14} /> 填入新条目</button>
      </div>
    {/if}
  </div>
</div>

<style>
  .mode-row button {
    flex: 1;
  }
  .len-row {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .len-label {
    flex-shrink: 0;
    font-size: var(--text-md);
    color: var(--text-secondary);
  }
  .len-range {
    flex: 1;
    min-width: 80px;
    padding: 0;
    border: 0;
    background: transparent;
    box-shadow: none;
    accent-color: var(--accent);
    cursor: pointer;
  }
  .len-num {
    width: 76px;
    flex: none;
    text-align: center;
    font-variant-numeric: tabular-nums;
  }
  .charset-grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px 12px;
  }
  .charset-grid label {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-size: var(--text-md);
    color: var(--text);
    cursor: pointer;
  }
  .charset-grid label.wide {
    grid-column: 1 / -1;
  }
  .result {
    font-size: 20px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.02em;
    line-height: 1.5;
  }
  .gen-actions {
    flex-wrap: wrap;
    align-items: center;
  }
  .gen-actions button {
    flex: 1 1 auto;
    white-space: nowrap;
  }
</style>
