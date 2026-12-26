<script lang="ts">
  import { api } from "$lib/api";
  import { GateActions, runProtectedAction } from "$lib/components/common/sensitive-action";
  import Icon from "$lib/components/common/Icon.svelte";
  import StrengthMeter from "$lib/components/common/StrengthMeter.svelte";
  import { writeClipboard } from "$lib/clipboard";
  import { historyReuse } from "$lib/domain";
  import type { Entry, SafeEntry } from "$lib/types";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { prefersReducedMotion } from "svelte/motion";
  import { fade } from "svelte/transition";

  let { entry, clipboardClearSeconds, onclose, ondone }: {
    entry: Entry;
    clipboardClearSeconds: number;
    onclose: () => void;
    ondone: () => void;
  } = $props();

  let newPw = $state("");
  let generated = $state(false);
  let revealed = $state(false);
  let saving = $state(false);
  let copied = $state(false);
  let err = $state("");
  let copyTimer: ReturnType<typeof setTimeout> | undefined = undefined;
  let historyWarn = $state("");
  let siblings: SafeEntry[] = $state([]);

  // 旧条目 password_changed_at 可能为 0（serde 缺省），此时不显示年龄
  const daysUsed = $derived(
    entry.password_changed_at > 0
      ? Math.max(0, Math.floor(Date.now() / 1000 / 86400) - Math.floor(entry.password_changed_at / 86400))
      : 0
  );

  async function generate() {
    err = "";
    historyWarn = "";
    const pw = await api.generatePassword({ length: 16, useLower: true, useUpper: true, useDigits: true, useSymbols: true, excludeAmbiguous: false });
    newPw = pw;
    generated = true;
    revealed = false;
    copied = false;
    // V20：重复组成员由后端聚合返回（SafeEntry），不再拉整库明文
    siblings = await api.duplicateSiblings(entry.id);
    try {
      // Task 3（审查 F-I1）：「生成新密码」是交互触发，历史复查同样经回退确认；
      // 取消/失败仍不阻塞生成本身
      const history = await runProtectedAction(GateActions.entryHistory, (t) => api.entryHistory(entry.id, t));
      const reuse = historyReuse(history, pw);
      if (reuse) historyWarn = `该密码曾在 ${new Date(reuse.changed_at * 1000).toLocaleString("zh-CN")} 使用过，建议重新生成`;
    } catch { /* 历史查询失败不阻塞生成 */ }
  }

  async function copyPw() {
    await writeClipboard(newPw);
    copied = true;
    clearTimeout(copyTimer);
    if (clipboardClearSeconds > 0) {
      copyTimer = setTimeout(async () => {
        await writeClipboard("");
        copied = false;
      }, clipboardClearSeconds * 1000);
      api.notifyCopied("新密码", clipboardClearSeconds);
    } else {
      api.notifyCopied("新密码", 0);
    }
  }

  async function closeAndClear() {
    clearTimeout(copyTimer);
    await writeClipboard("");
    onclose();
  }

  function openSite() {
    if (entry.url) void openUrl(entry.url);
  }

  async function confirm() {
    if (!newPw || saving) return;
    saving = true;
    err = "";
    try {
      await api.updateEntry({ ...entry, password: newPw });
      if (siblings.length > 0) {
        await api.updateEntriesPassword(siblings.map((s) => s.id), newPw);
      }
      clearTimeout(copyTimer);
      await writeClipboard("");
      copied = false;
      ondone();
    } catch (e) {
      err = `保存失败：${String(e)}`;
      saving = false;
    }
  }
</script>

<div class="modal-backdrop" out:fade={{ duration: prefersReducedMotion.current ? 0 : 150 }}>
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="modal" onclick={(e) => e.stopPropagation()}>
    <div class="modal-head">
      <h2>修改密码 · {entry.title}</h2>
      <button class="btn-icon" title="关闭" onclick={closeAndClear}><Icon name="x" size={15} /></button>
    </div>

    <div class="assistant-meta">
      {#if entry.password_changed_at > 0}<span>当前密码已用 {daysUsed} 天</span>{/if}
      {#if entry.url}<span>{entry.url}</span>{/if}
    </div>

    {#if !generated}
      <button class="btn-primary" onclick={() => void generate()}>生成新密码</button>
      <p class="hint">将生成 16 位混合新密码。复制后在站点完成修改，最后点「已完成修改，保存」落库——不点保存不改变任何数据。</p>
    {:else}
      <div class="field">新密码
        <div class="pw-row">
          <input class="pw-input" type={revealed ? "text" : "password"} bind:value={newPw} />
          <button class="btn-ghost btn-icon" title="显示/隐藏" onclick={() => (revealed = !revealed)}>
            <Icon name={revealed ? "eye-off" : "eye"} size={13} />
          </button>
          <button class="btn-ghost" onclick={() => void copyPw()}>{copied ? "已复制" : "复制"}</button>
        </div>
        <StrengthMeter value={newPw} />
      </div>

      {#if historyWarn}
        <div class="history-warn">⚠ {historyWarn}</div>
      {/if}

      <div class="row">
        <button class="btn-secondary" onclick={() => void generate()}>再生成</button>
        {#if entry.url}
          <button class="btn-secondary" onclick={openSite}>打开站点修改</button>
        {:else}
          <span class="hint">该条目无网址，请在站点自行修改</span>
        {/if}
      </div>

      {#if siblings.length > 0}
        <p class="hint">另 {siblings.length} 条重复密码条目将一并更新：{siblings.slice(0, 3).map((s) => s.title || s.url || "（无标题）").join("、")}{siblings.length > 3 ? " 等" : ""}</p>
      {/if}

      <button class="btn-primary" disabled={saving} onclick={() => void confirm()}>
        {saving ? "保存中…" : "已完成修改，保存"}
      </button>
    {/if}

    {#if err}
      <div class="error">{err}</div>
    {/if}

    <div class="row">
      <button class="btn-secondary" onclick={closeAndClear}>取消</button>
    </div>
  </div>
</div>

<style>
  .assistant-meta {
    display: flex;
    gap: 10px;
    flex-wrap: wrap;
    font-size: 12.5px;
    color: var(--text-muted);
    margin: 10px 0 14px;
    word-break: break-all;
  }
  .pw-row {
    display: flex;
    gap: 6px;
  }
  .pw-input {
    flex: 1;
    min-width: 0;
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  }
  .history-warn {
    font-size: 12px;
    color: var(--health-reused);
    margin: 4px 0;
  }
</style>
