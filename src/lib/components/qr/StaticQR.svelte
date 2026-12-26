<script lang="ts">
  /**
   * 通用静态二维码弹窗：显示单个 QR（otpauth 迁移 / 恢复码等文本）。
   * 用 fast-qr-wasm 渲染（?url 导入，vite 资源管线处理 dev/build 路径）。
   */
  import { onMount } from "svelte";
  import { prefersReducedMotion } from "svelte/motion";
  import { fade } from "svelte/transition";
  import initFQ, { QrRenderer } from "@raptorqr/fast-qr-wasm";
  import fqWasmUrl from "@raptorqr/fast-qr-wasm/wasm/raptorqr_fast_qr_wasm_bg.wasm?url";
  import { getMaxByteCapacity, getMinVersion } from "@raptorqr/core/qr/qr_encode";
  import Icon from "$lib/components/common/Icon.svelte";

  let { text, title, hint, onclose }: { text: string; title: string; hint?: string; onclose: () => void } = $props();

  let canvas = $state<HTMLCanvasElement | null>(null);
  let status = $state("正在生成二维码…");
  let error = $state("");

  onMount(() => {
    void render();
  });

  async function render() {
    try {
      const wasm = await initFQ(fqWasmUrl);
      const renderer = new QrRenderer();
      const encoder = new TextEncoder();
      // 版本自适应：内容短用低版本（QR 小、好扫），上限 V30（实测可靠）
      // ⚠ 不能用 createQRTransferProfile(v).maxPacketSize：其 normalizeQRVersion 只认
      // [10,15,20,25,30,35,40]，v=5 会被静默替换成 V20 导致容量虚高、选出版本过小。
      const bytes = encoder.encode(text);
      if (bytes.length > getMaxByteCapacity(30, "L")) {
        error = "内容过长，无法生成二维码（上限约 2KB）";
        return;
      }
      const version = Math.max(getMinVersion(bytes.length, "L"), 5);
      // 渲染失败（理论容量与实际有细微出入）则升版重试，V30 封顶
      let side = 0;
      for (let v = version; v <= 30; v++) {
        try {
          side = renderer.render_rgba(bytes, v, 0 /* L */, 4);
          break;
        } catch {
          if (v >= 30) throw new Error("内容过长，无法生成二维码（上限约 2KB）");
        }
      }
      const length = side * side * 4;
      const view = new Uint8ClampedArray(wasm.memory.buffer, renderer.rgba_ptr(), length);
      const copy = new Uint8ClampedArray(length);
      copy.set(view);
      const img = new ImageData(copy, side, side);
      if (canvas) {
        canvas.width = img.width;
        canvas.height = img.height;
        const ctx = canvas.getContext("2d")!;
        ctx.fillStyle = "#ffffff";
        ctx.fillRect(0, 0, canvas.width, canvas.height);
        ctx.putImageData(img, 0, 0);
      }
      status = "";
    } catch (e) {
      error = `二维码生成失败：${String(e)}`;
    }
  }
</script>

<div class="modal-backdrop static-qr-backdrop" out:fade={{ duration: prefersReducedMotion.current ? 0 : 150 }}>
  <div class="static-qr">
    <div class="modal-head">
      <h2>{title}</h2>
      <button class="btn-icon" title="关闭" onclick={onclose}><Icon name="x" size={15} /></button>
    </div>
    <div class="qr-box">
      <canvas bind:this={canvas}></canvas>
      {#if status}<p class="hint" role="status">{status}</p>{/if}
      {#if error}<p class="error" role="alert">{error}</p>{/if}
    </div>
    {#if hint}<p class="hint">{hint}</p>{/if}
    <div class="row">
      <button class="btn-secondary" onclick={onclose}>关闭</button>
    </div>
  </div>
</div>

<style>
  .static-qr-backdrop {
    background: var(--overlay-scrim);
    backdrop-filter: blur(8px);
  }
  .static-qr {
    background: linear-gradient(var(--skin-surface-overlay), var(--skin-surface-overlay)), var(--surface-elevated);
    border: 1px solid var(--border);
    box-shadow: var(--shadow-lg);
    border-radius: var(--radius-lg);
    padding: 20px;
    width: min(420px, 92vw);
    max-height: 92vh;
    overflow: auto;
  }
  .qr-box {
    display: flex;
    flex-direction: column;
    align-items: center;
    background: #fff;
    border-radius: var(--radius-md);
    padding: 14px;
    margin: 12px 0;
  }
  .qr-box canvas {
    max-width: 100%;
    height: auto;
    /* 不用 pixelated：canvas 逻辑尺寸小（V5 仅 148px），CSS 放大到弹窗宽时
       pixelated 非整数缩放会在 WebView2 重绘时像素抖动（用户反馈「闪动」） */
  }
  .hint {
    color: var(--text-secondary);
    font-size: 13px;
    line-height: 1.7;
    margin: 8px 0;
    text-align: center;
  }
  .error {
    color: var(--danger);
    font-size: 13px;
    margin: 8px 0;
  }
</style>
