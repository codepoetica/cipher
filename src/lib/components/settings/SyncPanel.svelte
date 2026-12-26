<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "$lib/api";
  import type { SyncConfigView, SyncStatusView } from "$lib/types";

  let status = $state<SyncStatusView | null>(null);
  let config = $state<SyncConfigView | null>(null);

  // 表单：地址/用户名在挂载时从已存配置回填（非秘密）；密码仅出向，绝不回显后端值
  let url = $state("");
  let username = $state("");
  let password = $state("");
  let certPemInput = $state("");

  let busy = $state(false);
  let error = $state("");
  let notice = $state("");
  let testResult = $state("");

  onMount(() => {
    void (async () => {
      await refresh();
      // 仅回填地址/用户名；密码后端不回传，保持为空（占位符提示「留空保持原值」）
      if (!url) url = config?.url ?? "";
      if (!username) username = config?.username ?? "";
    })();
  });

  /** 操作后统一刷新：状态 + 配置（含已钉住指纹） */
  async function refresh(): Promise<void> {
    error = "";
    try {
      const [s, c] = await Promise.all([api.syncStatus(), api.syncGetConfig()]);
      status = s;
      config = c;
    } catch (e) {
      error = String(e);
    }
  }

  /** 统一的忙碌/错误包装：所有错误内联展示（后端已是中文文案） */
  async function run(action: () => Promise<void>): Promise<void> {
    if (busy) return;
    busy = true;
    error = "";
    notice = "";
    testResult = "";
    try {
      await action();
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  function saveConfig(): void {
    void run(async () => {
      await api.syncSetConfig(url, username, password);
      password = ""; // 用毕即清，不留输入框
      notice = "同步配置已保存";
      await refresh();
    });
  }

  function testConnection(): void {
    void run(async () => {
      const res = await api.syncTest(url, username, password, certPemInput);
      testResult = res === null ? "连接成功" : `连接失败：${res}`;
      await refresh(); // 测试可能置 first_sync_pending 相位，刷新后相位区出现
    });
  }

  function syncNow(): void {
    void run(async () => {
      const r = await api.syncNow();
      const what =
        r.action === "push"
          ? "已推送本机数据到 NAS"
          : r.action === "pull"
            ? "已从 NAS 拉取远程数据"
            : r.action === "conflict"
              ? "检测到冲突：本机版本已备份，已采用远程版本"
              : "本机与远程一致，无需同步";
      notice = r.note ? `${what}（本机备份：${r.note}）` : what;
      await refresh();
    });
  }

  function resolveFirst(choice: "adopt_remote" | "use_local"): void {
    void run(async () => {
      await api.syncResolveFirst(choice);
      notice = choice === "adopt_remote" ? "已采用远程数据（本机版本已自动备份）" : "已用本机数据覆盖远程";
      await refresh();
    });
  }

  function revalidate(): void {
    void run(async () => {
      await api.syncRevalidate();
      notice = "已重新验证同步";
      await refresh();
    });
  }

  function clearCert(): void {
    void run(async () => {
      await api.syncClearCert();
      certPemInput = "";
      notice = "已清除已信任证书，恢复系统 CA 校验";
      await refresh();
    });
  }

  /** TOFU 一键信任:探测已存配置地址的对端证书,展示指纹确认后钉住(含主机名放宽) */
  function trustCertTofu(): void {
    void run(async () => {
      const fingerprint = await api.syncTrustCert();
      certPemInput = "";
      notice = `已信任 NAS 证书（SHA-256 前 16 位：${fingerprint.slice(0, 16)}…），IP 访问现在可用`;
      await refresh();
    });
  }

  /** 远端文件字节数 → 人类可读 */
  function formatBytes(n: number | null): string {
    if (n === null) return "";
    if (n < 1024) return `${n} B`;
    if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
    return `${(n / 1024 / 1024).toFixed(2)} MB`;
  }

  const lastSyncText = $derived(
    status && status.last_sync_at > 0
      ? new Date(status.last_sync_at * 1000).toLocaleString("zh-CN")
      : "从未同步",
  );
</script>

<section class="sync-panel" aria-labelledby="sync-heading">
  <div class="set-title" id="sync-heading">NAS 同步（WebDAV）</div>

  {#if status && !status.configured}
    <span class="hint">尚未配置同步。填写 NAS 的 WebDAV 地址与账号后保存，本机数据将与 NAS 自动保持一致。</span>
  {/if}

  <!-- ① 配置表单 -->
  <label class="field">NAS 地址（WebDAV）
    <input type="text" bind:value={url} placeholder="如 https://nas.local:5006/webdav/cipher/vault.enc（完整文件路径；不带路径时自动补 /vault.enc）" class="input-mono" autocomplete="off" />
  </label>
  <label class="field">用户名
    <input type="text" bind:value={username} placeholder="WebDAV 账号" autocomplete="off" />
  </label>
  <label class="field">密码
    <input type="password" bind:value={password} placeholder="留空保持原值" autocomplete="new-password" />
  </label>
  <div class="row">
    <button type="button" class="btn-primary" disabled={busy} onclick={saveConfig}>保存配置</button>
    <button type="button" class="btn-secondary" disabled={busy} onclick={testConnection}>测试连接</button>
  </div>
  {#if testResult}
    <p class="sync-result" class:sync-result-error={testResult !== "连接成功"} role="status">{testResult}</p>
  {/if}

  <!-- ② 相位区：仅在等待确认/已暂停时接管，normal 才提供「立即同步」 -->
  {#if status?.phase === "first_sync_pending"}
    <div class="sync-phase" role="alert">
      <p>
        远程已存在同步数据{status.remote_size !== null ? `（约 ${formatBytes(status.remote_size)}）` : ""}。
        请选择首次同步的方向：
      </p>
      <div class="row">
        <button type="button" class="btn-primary" disabled={busy} onclick={() => resolveFirst("adopt_remote")}>采用远程（自动备份本机）</button>
        <button type="button" class="btn-secondary" disabled={busy} onclick={() => resolveFirst("use_local")}>用本机覆盖远程</button>
      </div>
    </div>
  {:else if status?.phase === "paused_key_mismatch"}
    <div class="sync-phase" role="alert">
      <p>⚠ 同步已暂停：远程数据由不同的主密码加密，与本机密钥不匹配。请先对齐两侧主密码，再重新验证。</p>
      <div class="row">
        <button type="button" class="btn-primary" disabled={busy} onclick={revalidate}>重新验证同步</button>
      </div>
    </div>
  {:else if status?.phase === "normal" && status.configured}
    <div class="row">
      <button type="button" class="btn-secondary" disabled={busy} onclick={syncNow}>立即同步</button>
    </div>
  {/if}

  <!-- ③ 证书区：TOFU 一键信任 + 手动粘贴备选 + 已钉住指纹 -->
  <details class="sync-cert">
    <summary>自签证书{config?.pinned_cert_sha256 ? "（已信任）" : "（可选）"}</summary>
    <div class="row">
      <button type="button" class="btn-secondary" disabled={busy} onclick={trustCertTofu}>
        获取并信任 NAS 证书（一键）
      </button>
      <span class="hint">自动抓取对端证书、钉死指纹；用 IP 访问自签 NAS 必用</span>
    </div>
    <label class="field">粘贴 NAS 自签证书 PEM（手动备选；测试连接与保存时会一并使用；留空 = 复用已保存证书）
      <textarea
        bind:value={certPemInput}
        rows="4"
        class="sync-pem"
        placeholder="-----BEGIN CERTIFICATE-----"
        spellcheck="false"
      ></textarea>
    </label>
    {#if config?.pinned_cert_sha256}
      <div class="field">已信任证书指纹（SHA-256）
        <div class="sync-fingerprint">{config.pinned_cert_sha256}</div>
      </div>
      <div class="row">
        <button type="button" class="btn-danger" disabled={busy} onclick={clearCert}>清除已信任证书</button>
      </div>
    {/if}
  </details>

  <!-- ④ 状态区 -->
  {#if status?.configured}
    <div class="sync-state">
      <span class="hint">上次同步：{lastSyncText}</span>
      {#if status.last_error}
        <span class="hint error">最近错误：{status.last_error}</span>
      {/if}
      {#if status.conflict_flag}
        <span class="hint error">⚠ 检测到同步冲突：本机版本已自动备份，已采用远程版本。可先在「数据 → 导出」核对后保留需要的一侧。</span>
      {/if}
    </div>
  {/if}

  {#if notice}<p class="sync-result" role="status">{notice}</p>{/if}
  {#if error}<p class="sync-result sync-result-error" role="alert">{error}</p>{/if}
</section>

<style>
  .sync-panel {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .sync-cert {
    padding-top: 10px;
    border-top: 1px solid var(--border);
  }
  .sync-cert summary {
    color: var(--text-secondary);
    cursor: pointer;
  }
  .sync-cert[open] {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .sync-pem {
    width: 100%;
    padding: 8px 10px;
    background: var(--field);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    color: var(--text);
    font-family: var(--font-mono);
    font-size: 12px;
    line-height: 1.5;
    resize: vertical;
  }
  .sync-pem:focus-visible {
    outline: none;
    border-color: var(--accent-text);
    box-shadow: var(--focus-ring);
  }
  .sync-fingerprint {
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-secondary);
    word-break: break-all;
  }
  .sync-phase {
    padding: 10px 12px;
    border: 1px solid color-mix(in srgb, var(--warn) 45%, transparent);
    border-radius: var(--radius-md);
    background: color-mix(in srgb, var(--warn) 10%, transparent);
  }
  .sync-phase p {
    margin: 0 0 8px;
    font-size: 13px;
    color: var(--text);
  }
  .sync-state {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .sync-result {
    margin: 0;
    font-size: 13px;
    color: var(--success);
  }
  .sync-result-error {
    color: var(--danger);
  }
</style>
