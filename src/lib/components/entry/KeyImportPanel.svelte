<script lang="ts">
  import { api } from "$lib/api";
  import type { KeyParseView, KeySecretView } from "$lib/types";
  import Icon from "$lib/components/common/Icon.svelte";
  import ConfirmModal from "$lib/components/common/ConfirmModal.svelte";
  import { GateActions, runProtectedAction } from "$lib/components/common/sensitive-action";

  /** 与后端 keys.rs MAX_KEY_TEXT_BYTES 一致：导入文本上限 64KB（文件选择前置校验，后端仍强制） */
  const MAX_KEY_TEXT_BYTES = 64 * 1024;

  let {
    /** 条目 id：仅已入库条目提供「移除密钥」通道（新建条目尚无库内密钥可移除） */
    entryId = null,
    /** 条目当前已有密钥元数据（编辑态回显；无 blob） */
    currentKey = null,
    /** 解析成功待保存的密钥材料：父级（EntryForm）在保存时随条目写库后清空 */
    pendingKey = $bindable(null),
    /** 库内密钥已移除回调（父级刷新） */
    onremoved,
  }: {
    entryId?: string | null;
    currentKey?: KeySecretView | KeyParseView | null;
    pendingKey?: KeyParseView | null;
    onremoved?: () => void | Promise<void>;
  } = $props();

  let keyText = $state("");
  /** 口令：仅导入解析时用、仅出向（传给 key_parse 后即刻清空，永不存储） */
  let passphrase = $state("");
  let parsing = $state(false);
  let error = $state("");
  let removeConfirm = $state(false);

  /** 表单内指纹全串展示（保存前核对密钥身份）；卡片列表才做「尾 8 位」截短 */
  const currentFp = $derived(currentKey?.fingerprint ?? "");
  const pendingFp = $derived(pendingKey?.fingerprint ?? "");

  async function parseNow(text: string) {
    error = "";
    if (!text.trim()) return;
    parsing = true;
    try {
      const view = await api.keyParse(text, passphrase.trim() ? passphrase : null);
      pendingKey = view; // 解析视图（含一次性 blob）交父级随保存写库，本组件不渲染 blob
      keyText = ""; // 私钥原文用毕即清
    } catch (e) {
      error = typeof e === "string" && e ? e : String(e); // 静态文案（不含密钥片段）
    } finally {
      passphrase = ""; // 成败都清：口令仅出向
      parsing = false;
    }
  }

  let fileInput: HTMLInputElement | undefined = $state(undefined);
  function pickFile() {
    fileInput?.click();
  }
  async function onFileChange(e: Event) {
    const input = e.target as HTMLInputElement;
    const file = input.files?.[0];
    input.value = ""; // 允许重复选择同一文件
    if (!file) return;
    if (file.size > MAX_KEY_TEXT_BYTES) {
      error = "私钥超过 64KB 上限";
      return;
    }
    try {
      await parseNow(await file.text());
    } catch {
      error = "读取文件失败，请确认文件有效";
    }
  }

  /** 放弃待保存的解析结果：连同内存中的 blob 一起丢弃 */
  function discardPending() {
    pendingKey = null;
    error = "";
  }

  /** 移除库内密钥：确认弹层 + 门控 key_remove（与导出同级敏感；绝不提供无门移除） */
  async function confirmRemove() {
    removeConfirm = false;
    if (!entryId) return;
    error = "";
    try {
      await runProtectedAction(GateActions.removeKey, (t) => api.keyRemove(entryId, t));
      onremoved?.();
    } catch (e) {
      error = typeof e === "string" && e ? e : String(e);
    }
  }
</script>

<div class="field">
  <span class="field-label">SSH/GPG 密钥</span>
  {#if pendingKey}
    <!-- 解析成功待保存：算法/指纹/注释预览确认；blob 绝不渲染 -->
    <div class="keyp-preview">
      <Icon name="key" size={13} />
      <span class="key-badge">{pendingKey.algo || pendingKey.format}</span>
      {#if pendingFp}<span class="keyp-fp mono" title="SHA256 指纹（保存前请核对）">{pendingFp}</span>{/if}
      {#if pendingKey.comment}<span class="keyp-comment">{pendingKey.comment}</span>{/if}
      <button type="button" class="btn-ghost" onclick={discardPending}>放弃</button>
    </div>
    {#if pendingKey.format === "gpg"}
      <span class="keyp-hint">⚠ PGP 私钥块按原样保存（暂不解析算法/指纹）</span>
    {:else if !pendingKey.algo}
      <span class="keyp-hint">⚠ 私钥带口令且未解析：可填写口令后重新解析出指纹</span>
    {/if}
    {#if currentKey}
      <span class="keyp-hint">保存后将替换条目当前关联的密钥</span>
    {/if}
  {:else}
    {#if currentKey}
      <div class="keyp-preview keyp-current">
        <Icon name="key" size={13} />
        <span class="keyp-label">已关联密钥</span>
        <span class="key-badge">{currentKey.algo || currentKey.format}</span>
        {#if currentFp}<span class="keyp-fp mono" title={currentKey.fingerprint}>{currentFp}</span>{/if}
        {#if currentKey.comment}<span class="keyp-comment">{currentKey.comment}</span>{/if}
        {#if entryId}
          <button type="button" class="btn-ghost keyp-remove" onclick={() => (removeConfirm = true)}>移除密钥</button>
        {/if}
      </div>
      <span class="keyp-hint">粘贴新的私钥可替换当前密钥</span>
    {/if}
    <textarea
      class="mono"
      rows={4}
      bind:value={keyText}
      onkeydown={(e) => { if ((e.metaKey || e.ctrlKey) && e.key === "Enter") void parseNow(keyText); }}
      placeholder="粘贴 OpenSSH 私钥内容…（或选择文件）"
    ></textarea>
    <div class="row input-row">
      <input
        type="password"
        aria-label="私钥口令"
        bind:value={passphrase}
        placeholder="私钥口令（仅用于解析指纹，不会保存）"
      />
      <button type="button" class="btn-ghost" onclick={pickFile}>选择文件</button>
      <button type="button" class="btn-ghost" disabled={!keyText.trim() || parsing} onclick={() => void parseNow(keyText)}>
        {parsing ? "解析中…" : "解析"}
      </button>
      <input type="file" bind:this={fileInput} onchange={onFileChange} hidden />
    </div>
    <span class="keyp-hint">支持 OpenSSH 私钥（≤64KB）；带口令键可留空口令，仅标注不解析</span>
  {/if}
  {#if error}<div class="keyp-error">{error}</div>{/if}
</div>

{#if removeConfirm}
  <ConfirmModal
    title="移除密钥材料"
    message="将从条目移除已保存的 SSH/GPG 私钥材料（导出前无法再找回）。移除后需重新导入才能恢复。"
    confirmText="确认移除"
    onConfirm={() => void confirmRemove()}
    onCancel={() => (removeConfirm = false)}
  />
{/if}

<style>
  textarea {
    width: 100%;
    resize: vertical;
    font: inherit;
  }
  .keyp-preview {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    color: var(--accent-text);
  }
  .keyp-current {
    color: var(--text);
  }
  .key-badge {
    flex-shrink: 0;
    font-family: var(--font-mono);
    font-size: 12px;
    font-weight: 600;
    color: var(--accent-text);
    background: var(--accent-soft);
    border: 1px solid transparent;
    border-radius: 999px;
    padding: 1px 10px;
  }
  .keyp-fp {
    flex-shrink: 0;
    font-size: 12px;
    letter-spacing: 1px;
    color: var(--text);
    overflow-wrap: anywhere;
  }
  .keyp-label {
    font-size: 12px;
    color: var(--text);
    opacity: 0.75;
  }
  .keyp-comment {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 12px;
    color: var(--text);
    opacity: 0.75;
  }
  .keyp-remove {
    margin-left: auto;
    color: var(--health-reused, #d64545);
  }
  .keyp-hint {
    display: block;
    margin-top: 4px;
    font-size: 12px;
    color: var(--text-secondary, var(--text));
    opacity: 0.7;
  }
  .keyp-error {
    margin-top: 6px;
    font-size: 12px;
    color: var(--health-reused, #d64545);
  }
</style>
