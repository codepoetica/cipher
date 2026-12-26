<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "$lib/api";
  import type { OffsiteConfigView, OffsiteStatusView } from "$lib/types";

  let status = $state<OffsiteStatusView | null>(null);
  let config = $state<OffsiteConfigView | null>(null);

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
      const [s, c] = await Promise.all([api.offsiteStatus(), api.offsiteGetConfig()]);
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
      // certPem 先去首尾空白再上送；留空 = 不传（后端 None = 保持已存证书），有内容 = 替换
      const pem = certPemInput.trim();
      await api.offsiteSetConfig(url, username, password, pem ? pem : undefined);
      password = ""; // 用毕即清，不留输入框
      certPemInput = "";
      notice = "异地备份配置已保存";
      await refresh();
    });
  }

  function testConnection(): void {
    void run(async () => {
      // 密码/证书留空 = 复用已保存值（后端口径）；成功无返回值
      await api.offsiteTest(url, username, password, certPemInput);
      testResult = "连接成功";
      await refresh();
    });
  }

  function pushNow(): void {
    void run(async () => {
      await api.offsitePushNow(); // 后端推送完成才返回；当日快照缺失 → Ok 跳过
      notice = "推送完成";
      await refresh(); // 状态行显示新的上次推送时间/最近错误
    });
  }

  const lastPushText = $derived(
    status && status.last_push_at > 0
      ? new Date(status.last_push_at * 1000).toLocaleString("zh-CN")
      : "从未推送",
  );
</script>

<section class="offsite-panel" aria-labelledby="offsite-heading">
  <div class="set-title" id="offsite-heading">异地备份</div>

  {#if status && !status.configured}
    <span class="hint">尚未配置异地备份。填写 WebDAV 地址与账号保存后，每日自动备份的密文快照会再推一份到异地。</span>
  {/if}

  <!-- ① 配置表单 -->
  <label class="field">异地备份地址（WebDAV）
    <input type="text" bind:value={url} placeholder="如 https://nas.local:5006/webdav/cipher（基础目录；当日快照自动上传为 backup-YYYYMMDD.enc）" class="input-mono" autocomplete="off" />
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
    <p class="offsite-result" role="status">{testResult}</p>
  {/if}

  <!-- ② 立即推送：仅已配置可用 -->
  {#if status?.configured}
    <div class="row">
      <button type="button" class="btn-secondary" disabled={busy} onclick={pushNow}>立即推送</button>
      <span class="hint">把当日自动备份的密文快照推送到异地（同日重推幂等）</span>
    </div>
  {/if}

  <!-- ③ 证书区：手动粘贴 PEM（与同步面板同一 TOFU 钉住语义；留空 = 复用已存证书） -->
  <details class="offsite-cert">
    <summary>自签证书{config?.pinned_cert_sha256 ? "（已信任）" : "（可选）"}</summary>
    <label class="field">粘贴 NAS 自签证书 PEM（保存与测试连接时一并使用；留空 = 复用已保存证书）
      <textarea
        bind:value={certPemInput}
        rows="4"
        class="offsite-pem"
        placeholder="-----BEGIN CERTIFICATE-----"
        spellcheck="false"
      ></textarea>
    </label>
    {#if config?.pinned_cert_sha256}
      <div class="field">已信任证书指纹（SHA-256）
        <div class="offsite-fingerprint">{config.pinned_cert_sha256}</div>
      </div>
    {/if}
  </details>

  <!-- ④ 状态行：上次推送 + 最近错误（侧车数据，锁定/未配置也照常显示最近一次结果） -->
  {#if status}
    <div class="offsite-state">
      <span class="hint">上次推送：{lastPushText}</span>
      {#if status.last_error}
        <span class="hint error">最近错误：{status.last_error}</span>
      {/if}
    </div>
  {/if}

  {#if notice}<p class="offsite-result" role="status">{notice}</p>{/if}
  {#if error}<p class="offsite-result offsite-result-error" role="alert">{error}</p>{/if}
</section>

<style>
  .offsite-panel {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .offsite-cert {
    padding-top: 10px;
    border-top: 1px solid var(--border);
  }
  .offsite-cert summary {
    color: var(--text-secondary);
    cursor: pointer;
  }
  .offsite-cert[open] {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .offsite-pem {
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
  .offsite-pem:focus-visible {
    outline: none;
    border-color: var(--accent-text);
    box-shadow: var(--focus-ring);
  }
  .offsite-fingerprint {
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-secondary);
    word-break: break-all;
  }
  .offsite-state {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .offsite-result {
    margin: 0;
    font-size: 13px;
    color: var(--success);
  }
  .offsite-result-error {
    color: var(--danger);
  }
</style>
