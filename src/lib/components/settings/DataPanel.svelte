<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "$lib/api";
  import { GateActions, gateErrorMessage, runProtectedAction } from "$lib/components/common/sensitive-action";
  import Icon from "$lib/components/common/Icon.svelte";
  import SyncPanel from "./SyncPanel.svelte";
  import OffsitePanel from "./OffsitePanel.svelte";
  import ImportPreviewModal from "./ImportPreviewModal.svelte";
  import QRTransferSender from "$lib/components/qr/QRTransferSender.svelte";
  import QRImportCamera from "$lib/components/qr/QRImportCamera.svelte";

  let vaultPath = $state("");
  let backupDir = $state("");
  let backupCount = $state(0);
  let message = $state("");
  let restoreOpen = $state(false);
  let restorePassword = $state("");
  let importOpen = $state(false);
  let qrSenderOpen = $state(false);
  let qrImportOpen = $state(false);

  onMount(async () => {
    vaultPath = await api.getVaultPath();
    try {
      const [dir, count] = await api.backupInfo();
      backupDir = dir;
      backupCount = count;
    } catch {
      // 备份目录尚未创建时保持默认值
    }
  });

  async function doExportBackup() {
    try {
      const p = await api.exportEncryptedBackup();
      message = `已导出加密备份：${p}`;
    } catch (e) {
      message = String(e);
    }
  }

  async function doExportCsv() {
    try {
      // 明文导出门生物失败走主密码回退确认（仅重试一次）
      await runProtectedAction(GateActions.exportPlaintext, (t) => api.exportCsvFile(t));
      message = "已导出 CSV（含明文密码，请妥善保管）";
    } catch (e) {
      message = gateErrorMessage(e);
    }
  }

  async function doExportJson() {
    try {
      await runProtectedAction(GateActions.exportPlaintext, (t) => api.exportJsonFile(t));
      message = "已导出 JSON 备份（含明文密码，请妥善保管）";
    } catch (e) {
      message = gateErrorMessage(e);
    }
  }

  async function doExportHtml() {
    try {
      await runProtectedAction(GateActions.exportPlaintext, (t) => api.exportHtmlFile(t));
      message = "已导出 HTML 只读版（含明文密码，请妥善保管）";
    } catch (e) {
      message = gateErrorMessage(e);
    }
  }

  async function doRestore() {
    if (!restorePassword) {
      message = "请输入备份密码";
      return;
    }
    try {
      const n = await api.importEncryptedBackup(restorePassword);
      message = `已从备份恢复 ${n} 条条目`;
      restorePassword = "";
      restoreOpen = false;
    } catch (e) {
      message = String(e);
    }
  }
</script>

<section aria-labelledby="data-heading">
  <div class="set-block">
    <div class="set-title" id="data-heading"><Icon name="download" size={13} /> 数据</div>
    <div class="row">
      <button class="btn-secondary" onclick={() => (importOpen = true)}>导入…</button>
      <button class="btn-secondary" onclick={doExportCsv}>导出 CSV…</button>
      <button class="btn-secondary" onclick={doExportJson}>导出 JSON 备份…</button>
      <button class="btn-secondary" onclick={doExportHtml}>导出 HTML 只读版…</button>
    </div>
    <div class="path">{vaultPath}</div>
    <span class="hint">HTML 只读版为自包含离线快照（含明文密码、搜索与显隐），适合不装本 App 的设备查阅。</span>

    <div class="field">自动备份
      <div class="path backup-info">
        {#if backupDir}
          每日自动轮转 · 已保留 {backupCount} 份（最多 10 份）
          <span class="backup-dir">{backupDir}</span>
        {:else}
          首次修改数据后自动生成每日备份
        {/if}
      </div>
    </div>

    <label class="field">加密备份
      <div class="row">
        <button class="btn-secondary" onclick={doExportBackup}>导出加密备份…</button>
        <button class="btn-secondary" onclick={() => { restoreOpen = !restoreOpen; }}>恢复备份…</button>
        <button class="btn-secondary" onclick={() => (qrSenderOpen = true)}>用二维码传输到手机…</button>
        <button class="btn-secondary" onclick={() => (qrImportOpen = true)}>从手机扫码接收…</button>
      </div>
      <span class="hint">每天自动在数据目录保留最近 10 份加密备份；导出的 .cipher 文件用主密码保护；二维码传输为动态码流，适合无网/无数据线场景。</span>
    </label>
    {#if restoreOpen}
      <label class="field">恢复将覆盖当前全部条目，输入备份密码（可能是当前或历史主密码）
        <input type="password" bind:value={restorePassword} placeholder="备份密码" onkeydown={(e) => { if (e.key === "Enter") doRestore(); }} />
      </label>
      <div class="row">
        <button class="btn-danger" onclick={doRestore}>确认恢复</button>
        <button class="btn-secondary" onclick={() => { restoreOpen = false; restorePassword = ""; }}>取消</button>
      </div>
    {/if}
  </div>

  <div class="set-block">
    <div class="set-title"><Icon name="wifi" size={13} /> 云同步</div>
    <SyncPanel />
  </div>

  <div class="set-block">
    <div class="set-title"><Icon name="archive" size={13} /> 异地备份</div>
    <OffsitePanel />
  </div>
</section>
{#if message}<div class="settings-message" role="status" aria-live="polite">{message}</div>{/if}

{#if qrSenderOpen}
  <QRTransferSender onclose={() => (qrSenderOpen = false)} />
{/if}
{#if importOpen}
  <ImportPreviewModal
    onclose={() => (importOpen = false)}
    onImported={(n) => {
      importOpen = false;
      message = `已导入 ${n} 条`;
    }}
  />
{/if}
{#if qrImportOpen}
  <QRImportCamera
    onclose={() => (qrImportOpen = false)}
    onImported={(n) => {
      qrImportOpen = false;
      message = `已从手机导入 ${n} 条密码`;
    }}
  />
{/if}
