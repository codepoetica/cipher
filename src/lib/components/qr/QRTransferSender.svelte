<script lang="ts">
  /**
   * 密语 · 二维码动态流发送端（Phase 1）。
   * 把加密备份 bytes 编码为动态 QR 流全屏播放，手机端用 qr-receive 页面扫描接收。
   * 传输内容为 AES-256-GCM 密文，QR 流中旁人扫到也无法解密。
   */
  import { onMount } from "svelte";
  import { prefersReducedMotion } from "svelte/motion";
  import { fade } from "svelte/transition";
  import { api } from "$lib/api";
  import { pickOpticalSymbolSize, prepareOpticalTransfer, type PreparedTransfer } from "$lib/qr-transfer";
  import Icon from "$lib/components/common/Icon.svelte";
  import initFQ, { QrRenderer } from "@raptorqr/fast-qr-wasm";
  import initRQ from "@raptorqr/raptorq-wasm";
  // vite ?url 导入：让 wasm 走 vite 资源管线（dev/build 都正确），避免 wasm-bindgen
  // 默认 new URL(..., import.meta.url) 在 vite 预打包下指向 .vite/deps 的 404 路径
  import fqWasmUrl from "@raptorqr/fast-qr-wasm/wasm/raptorqr_fast_qr_wasm_bg.wasm?url";
  import rqWasmUrl from "@raptorqr/raptorq-wasm/wasm/raptorqr_raptorq_wasm_bg.wasm?url";

  let { onclose }: { onclose: () => void } = $props();

  type Phase = "idle" | "preparing" | "streaming" | "done";
  let phase: Phase = $state("idle");
  let error = $state("");
  let stats = $state("");
  let prepared: PreparedTransfer | null = $state(null);
  let sentFrames = $state(0);
  let fps = $state(0);
  let busy = $state(false);

  let canvas: HTMLCanvasElement | undefined = $state(undefined);
  let renderer: QrRenderer | null = null;
  let wasm: Awaited<ReturnType<typeof initFQ>> | null = null;
  let raf = 0;
  let lastTs = 0;
  let fpsWindow: number[] = [];
  let streamStart = 0;
  let stopFlag = false;
  /** 4d 速率限制：每帧显示 ≥2s。慢速稳定——手机 15fps 扫描下每帧约被扫 30 次，
   *  且降低自动抓拍/帧注入的时序可乘面。替代早期 10fps（100ms/帧）的快速闪烁。 */
  const MIN_FRAME_MS = 2000;
  const MIN_ROUNDS = 2;

  onMount(() => {
    void initWasm();
    return () => stop();
  });

  async function initWasm() {
    if (!wasm) {
      await initRQ(rqWasmUrl); // 预热 RaptorQ wasm（@raptorqr/core 内部 init() 复用模块缓存）
      wasm = await initFQ(fqWasmUrl);
      renderer = new QrRenderer();
    }
  }

  async function start() {
    if (busy) return;
    busy = true;
    error = "";
    try {
      phase = "preparing";
      const bytes = await api.exportEncryptedBackupBytes();
      if (bytes.length === 0) {
        error = "没有可传输的数据（保险库为空或已锁定）";
        phase = "idle";
        return;
      }
      prepared = await prepareOpticalTransfer(new Uint8Array(bytes), {
        filename: `cipher-backup-${Date.now()}.cipher`,
        mime: "application/octet-stream",
        symbolSize: pickOpticalSymbolSize(bytes.length),
      });
      stats = `${(prepared.totalBytes / 1024).toFixed(1)} KB → ${prepared.frames.length} 帧（源 ${prepared.meta.sourceCount} + 修复 ${prepared.meta.repairCount}），约 ${Math.max(10, prepared.frames.length * MIN_ROUNDS * 2)} 秒`;
      phase = "streaming";
      sentFrames = 0;
      fps = 0;
      fpsWindow = [];
      streamStart = performance.now();
      stopFlag = false;
      raf = requestAnimationFrame(tick);
    } catch (e) {
      phase = "idle";
      error = String(e);
    } finally {
      busy = false;
    }
  }

  function tick(ts: number) {
    if (stopFlag || !prepared || !canvas || !renderer || !wasm) return;
    // 4d 速率限制：每帧 ≥2s，保证手机稳定扫到且抑制自动抓拍
    if (ts - lastTs >= MIN_FRAME_MS) {
      const idx = sentFrames % prepared.frames.length;
      const frame = prepared.frames[idx]!;
      // scale=3：V30 约 405px（原 4 → 540px），手机上取景框才装得下完整二维码
      const side = renderer.render_rgba(frame, 30, 0, 3);
      const length = side * side * 4;
      const view = new Uint8ClampedArray(wasm.memory.buffer, renderer.rgba_ptr(), length);
      const copy = new Uint8ClampedArray(length);
      copy.set(view);
      const img = new ImageData(copy, side, side);
      canvas.width = img.width;
      canvas.height = img.height;
      const ctx = canvas.getContext("2d")!;
      ctx.fillStyle = "#ffffff";
      ctx.fillRect(0, 0, canvas.width, canvas.height);
      ctx.putImageData(img, 0, 0);
      sentFrames += 1;
      // 帧率统计（1 秒窗口）
      fpsWindow.push(ts);
      while (fpsWindow.length > 0 && ts - fpsWindow[0]! > 1000) fpsWindow.shift();
      fps = fpsWindow.length;
      lastTs = ts;
      // 结束条件：至少播放 2 轮 + 至少 10 秒（避免数据量小（1-2 帧）时一闪而过，手机来不及扫）
      if (sentFrames >= prepared.frames.length * 2 && performance.now() - streamStart >= 10_000) {
        finish();
        return;
      }
    }
    raf = requestAnimationFrame(tick);
  }

  function finish() {
    stopFlag = true;
    cancelAnimationFrame(raf);
    phase = "done";
  }

  function stop() {
    stopFlag = true;
    cancelAnimationFrame(raf);
  }

  function close() {
    stop();
    // 结束即清屏，避免敏感密文残留在画布
    if (canvas) {
      const ctx = canvas.getContext("2d")!;
      ctx.clearRect(0, 0, canvas.width, canvas.height);
    }
    onclose();
  }

  function fmtBytes(n: number): string {
    if (n < 1024) return `${n} B`;
    if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
    return `${(n / 1024 / 1024).toFixed(2)} MB`;
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="modal-backdrop qr-sender-backdrop" out:fade={{ duration: prefersReducedMotion.current ? 0 : 150 }}>
  <div class="qr-sender">
    <div class="modal-head">
      <h2>二维码传输</h2>
      <button class="btn-icon" title="关闭" onclick={close}><Icon name="x" size={15} /></button>
    </div>

    {#if phase === "idle" || phase === "preparing"}
      <p class="hint">
        将加密备份以动态二维码流发送到手机：<br />
        1. 手机浏览器打开接收页面（<span class="mono">qr-receive/index.html</span>，本地起服务后手机访问电脑局域网地址）<br />
        2. 点击「开始传输」，手机摄像头对准屏幕上的二维码<br />
        3. 传输内容为加密密文，扫码过程中旁人无法解密
      </p>
      {#if error}<div class="error" role="alert">{error}</div>{/if}
      <div class="row">
        <button class="btn-primary" onclick={start} disabled={busy || phase === "preparing"}>
          {phase === "preparing" ? "正在加密…" : "开始传输"}
        </button>
        <button class="btn-secondary" onclick={close}>取消</button>
      </div>
    {:else if phase === "streaming"}
      <div class="qr-stage">
        <canvas bind:this={canvas}></canvas>
        <div class="qr-overlay">
          <div class="qr-stats">
            <span>帧 {sentFrames}/{prepared?.frames.length}</span>
            <span>{fps} fps</span>
            <span>已发 {fmtBytes((sentFrames ?? 0) * (prepared?.meta.symbolSize ?? 0))}</span>
          </div>
        </div>
      </div>
      <p class="hint" role="status">{stats}</p>
      <p class="hint warn">请将手机摄像头对准屏幕并保持稳定；发送内容为密文，无需担心旁人扫到。</p>
      <div class="row">
        <button class="btn-danger" onclick={close}>停止并关闭</button>
      </div>
    {:else}
      <p class="ok-text" role="status">✅ 传输完成（已播放完整一轮）</p>
      <p class="hint">请在手机上确认文件已收到并保存；如未收到，可重新开始。</p>
      <div class="row">
        <button class="btn-primary" onclick={start}>重新传输</button>
        <button class="btn-secondary" onclick={close}>关闭</button>
      </div>
    {/if}
  </div>
</div>

<style>
  .qr-sender-backdrop {
    background: var(--overlay-scrim);
    backdrop-filter: blur(8px);
  }
  .qr-sender {
    background: linear-gradient(var(--skin-surface-overlay), var(--skin-surface-overlay)), var(--surface-elevated);
    border: 1px solid var(--border);
    box-shadow: var(--shadow-lg);
    border-radius: var(--radius-lg);
    padding: 20px;
    width: min(720px, 92vw);
    max-height: 92vh;
    overflow: auto;
  }
  .qr-stage {
    position: relative;
    display: flex;
    justify-content: center;
    background: #fff;
    border-radius: var(--radius-md);
    padding: 12px;
    margin: 10px 0;
  }
  .qr-stage canvas {
    max-width: 70%;
    height: auto;
    /* 不用 pixelated：自适应版本下小 QR（V5 仅 111px）会被 CSS 放大，
       pixelated 非整数缩放重绘时抖动（同 StaticQR 修复） */
  }
  .qr-overlay {
    position: absolute;
    bottom: 16px;
    left: 0;
    right: 0;
    display: flex;
    justify-content: center;
  }
  .qr-stats {
    background: rgba(14, 15, 26, 0.85);
    color: #eceef7;
    font-size: 12px;
    border-radius: var(--radius-full);
    padding: 4px 14px;
    display: flex;
    gap: 14px;
  }
  .hint {
    color: var(--text-secondary);
    font-size: 13px;
    line-height: 1.7;
    margin: 8px 0;
  }
  .hint.warn {
    color: var(--warn);
  }
  .ok-text {
    color: var(--success);
    font-weight: 600;
  }
  .row {
    display: flex;
    gap: 10px;
    margin-top: 12px;
  }
</style>
