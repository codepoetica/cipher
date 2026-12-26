<script lang="ts">
  /**
   * Phase 2：手机 → 电脑 反向接收。
   * Tauri 窗口内嵌摄像头扫码（手机屏幕上的动态二维码流）→ RaptorQ 重建
   * → 输主密码 → 导入 vault。
   */
  import { onMount } from "svelte";
  import { prefersReducedMotion } from "svelte/motion";
  import { fade } from "svelte/transition";
  import { api } from "$lib/api";
  import { OpticalReceiver, undoPreprocess } from "$lib/qr-transfer";
  import { prepareZXingModule, readBarcodes } from "zxing-wasm/reader";
  import Icon from "$lib/components/common/Icon.svelte";

  let { onclose, onImported }: { onclose: () => void; onImported: (count: number) => void } = $props();

  let video = $state<HTMLVideoElement | null>(null);
  let status = $state("正在加载扫码引擎…");
  let error = $state("");
  let progress = $state(0);
  let phase = $state<"scanning" | "done" | "error">("scanning");
  let receivedName = $state("");
  let receivedSize = $state("");
  let password = $state("");
  let importing = $state(false);
  let importResult = $state("");

  let stream: MediaStream | null = null;
  let receiver: OpticalReceiver | null = null;
  let received: { payload: Uint8Array; filename: string; mime: string } | null = null;
  let raf = 0;
  let lastScan = 0;

  onMount(() => {
    void init();
    return () => {
      cancelAnimationFrame(raf);
      stream?.getTracks().forEach((t) => t.stop());
    };
  });

  async function init() {
    try {
      await prepareZXingModule({
        equalityFn: Object.is,
        fireImmediately: true,
        // wasm 从 static/ 加载（zxing-wasm 的 exports 未暴露 wasm 子路径，无法 ?url 导入）
        overrides: { locateFile: () => "/wasm/zxing_reader.wasm" },
      });
      stream = await navigator.mediaDevices.getUserMedia({
        video: { facingMode: "environment" },
        audio: false,
      });
      if (video) {
        video.srcObject = stream;
        await video.play();
      }
      status = "等待信号…请将手机屏幕对准摄像头";
      raf = requestAnimationFrame(scanLoop);
    } catch (e) {
      error = `初始化失败：${String(e)}`;
      phase = "error";
    }
  }

  function scanLoop() {
    raf = requestAnimationFrame(scanLoop);
    const now = performance.now();
    if (now - lastScan < 100) return; // 10 fps 扫描
    lastScan = now;
    void scanOnce();
  }

  async function scanOnce() {
    if (phase !== "scanning" || !video || video.readyState < 2 || video.videoWidth === 0) return;
    const canvas = document.createElement("canvas");
    canvas.width = video.videoWidth;
    canvas.height = video.videoHeight;
    const ctx = canvas.getContext("2d", { willReadFrequently: true })!;
    ctx.drawImage(video, 0, 0);
    const image = ctx.getImageData(0, 0, canvas.width, canvas.height);
    let frames: Uint8Array[] = [];
    try {
      const results = await readBarcodes(image, {
        formats: ["QRCode"],
        tryHarder: true,
        maxNumberOfSymbols: 2,
        textMode: "Plain",
      });
      frames = results
        .filter((r) => r.isValid && r.symbology === "QRCode" && r.bytes.length > 0)
        .map((r) => new Uint8Array(r.bytes));
    } catch {
      return;
    }
    for (const f of frames) {
      receiver ??= new OpticalReceiver();
      try {
        const done = await receiver.push(f);
        if (done) {
          finishReceive(done);
          return;
        }
      } catch {
        // 坏帧忽略
      }
    }
    if (receiver && receiver.totalFrames) {
      const pct = Math.min(99, Math.round((receiver.receivedFrames / receiver.totalFrames) * 100));
      progress = pct;
      status = `已接收 ${receiver.receivedFrames}/${receiver.totalFrames} 帧（${pct}%）`;
    } else {
      status = "等待信号…请将手机屏幕对准摄像头";
    }
  }

  function finishReceive(done: { data: Uint8Array; valid: boolean; meta: Parameters<typeof undoPreprocess>[1] }) {
    cancelAnimationFrame(raf);
    stream?.getTracks().forEach((t) => t.stop());
    stream = null;
    if (!done.valid) {
      receiver = null;
      progress = 0;
      status = "⚠ 传输数据校验失败（可能被干扰），请重新开始传输";
      return;
    }
    const restored = undoPreprocess(done.data, done.meta);
    received = restored;
    receivedName = restored.filename || "received";
    receivedSize = `${(restored.payload.length / 1024).toFixed(1)} KB`;
    phase = "done";
    status = "接收完成，请输入主密码导入";
  }

  async function doImport() {
    if (!received || importing) return;
    importing = true;
    importResult = "";
    try {
      const count = await api.importEncryptedBackupBytes(Array.from(received.payload), password);
      importResult = `✅ 已导入 ${count} 条密码`;
      onImported(count);
    } catch (e) {
      importResult = `导入失败：${String(e)}`;
    } finally {
      importing = false;
    }
  }

  function restart() {
    receiver = null;
    received = null;
    progress = 0;
    password = "";
    importResult = "";
    phase = "scanning";
    void init();
  }
</script>

<div class="modal-backdrop qr-cam-backdrop" out:fade={{ duration: prefersReducedMotion.current ? 0 : 150 }}>
  <div class="qr-cam">
    <div class="modal-head">
      <h2>从手机扫码接收</h2>
      <button class="btn-icon" title="关闭" onclick={onclose}><Icon name="x" size={15} /></button>
    </div>

    {#if phase === "scanning"}
      <div class="cam-stage">
        <video bind:this={video} autoplay playsinline muted></video>
        <div class="cam-overlay"><div class="scan-window"></div></div>
      </div>
      <p class="hint" class:error={status.startsWith("⚠")} role={status.startsWith("⚠") ? "alert" : "status"}>{status}</p>
      <div class="progress-bar"><div class="progress-fill" style="width: {progress}%"></div></div>
      {#if error}<div class="error" role="alert">{error}</div>{/if}
      <div class="row">
        <button class="btn-secondary" onclick={onclose}>取消</button>
      </div>
    {:else if phase === "done"}
      <p class="ok-text" role="status">📥 接收完成</p>
      <p class="hint">文件：{receivedName}（{receivedSize}）</p>
      <p class="hint">输入保险库主密码以解密并导入：</p>
      <input type="password" placeholder="主密码" bind:value={password} onkeydown={(e) => e.key === "Enter" && doImport()} />
      <div class="row">
        <button class="btn-primary" onclick={doImport} disabled={importing || !password}>
          {importing ? "导入中…" : "解密并导入"}
        </button>
        <button class="btn-secondary" onclick={restart}>重新扫描</button>
      </div>
      {#if importResult}<p class="hint {importResult.startsWith("✅") ? "ok-text" : "error"}" role={importResult.startsWith("✅") ? "status" : "alert"}>{importResult}</p>{/if}
    {:else}
      <p class="error" role="alert">{error || "初始化失败"}</p>
      <div class="row">
        <button class="btn-secondary" onclick={onclose}>关闭</button>
      </div>
    {/if}
  </div>
</div>

<style>
  .qr-cam-backdrop {
    background: var(--overlay-scrim);
    backdrop-filter: blur(8px);
  }
  .qr-cam {
    background: linear-gradient(var(--skin-surface-overlay), var(--skin-surface-overlay)), var(--surface-elevated);
    border: 1px solid var(--border);
    box-shadow: var(--shadow-lg);
    border-radius: var(--radius-lg);
    padding: 20px;
    width: min(720px, 92vw);
    max-height: 92vh;
    overflow: auto;
  }
  .cam-stage {
    position: relative;
    width: 100%;
    aspect-ratio: 3 / 4;
    max-height: 55vh;
    background: #000;
    border-radius: var(--radius-md);
    overflow: hidden;
    margin: 10px 0;
  }
  .cam-stage video {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .cam-overlay {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    pointer-events: none;
  }
  .scan-window {
    width: 68%;
    height: 52%;
    border: 2px solid color-mix(in srgb, var(--accent-text) 90%, transparent);
    border-radius: 12px;
    box-shadow: 0 0 0 9999px rgba(0, 0, 0, 0.45);
  }
  .progress-bar {
    width: 100%;
    height: 6px;
    background: rgba(255, 255, 255, 0.1);
    border-radius: 999px;
    overflow: hidden;
    margin-top: 8px;
  }
  .progress-fill {
    height: 100%;
    background: linear-gradient(90deg, var(--accent), var(--accent-hover));
    transition: width 0.3s ease;
  }
  .hint {
    color: var(--text-secondary);
    font-size: 13px;
    line-height: 1.7;
    margin: 8px 0;
  }
  .ok-text {
    color: var(--success);
    font-weight: 600;
  }
  .error {
    color: var(--danger);
    font-size: 13px;
    margin: 8px 0;
  }
  input[type="password"] {
    width: 100%;
    padding: 10px 12px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border);
    background: var(--surface);
    color: var(--text-primary);
    font-size: 14px;
    margin: 6px 0;
  }
</style>
