<script lang="ts">
  import { onMount } from "svelte";
  import Icon from "$lib/components/common/Icon.svelte";
  import GlyphField from "$lib/components/common/GlyphField.svelte";
  import { api } from "$lib/api";

  /**
   * 主密码回退确认框（Task 3）：生物验证不可用/取消/失败后（2026-08-27 裁决不分类型），
   * 用主密码向 request_sensitive_fallback 换取绑定单一动作的一次性不透明令牌。
   * 令牌只经 onAuthorized 交给调用方的重试动作；主密码只在 IPC 参数中出现一次，
   * 确认 / 取消 / 卸载三条路径都即刻清空输入。绝不展示受保护内容本身。
   */
  let { action, onAuthorized, onCancel }: {
    action: string;
    onAuthorized: (token: string) => void;
    onCancel: () => void;
  } = $props();

  /** 动作名 → 用户可读目的文案（与 GATES 镜像；未登记动作回退通用文案） */
  const ACTION_LABELS: Record<string, string> = {
    copy_password: "复制密码",
    reveal_password: "显示密码",
    entry_history: "查看历史密码",
    export_plaintext: "导出明文",
    get_entry: "查看完整条目",
    settings_security: "关闭安全防护",
    settings_clipboard: "关闭防剪贴板历史",
    reveal_custom_field: "显示字段内容",
    copy_custom_field: "复制字段内容",
    change_master_password: "修改主密码",
    delete_vault: "删除保险库",
    export_key_secret: "导出私钥",
    key_remove: "移除密钥材料",
  };
  const purpose = $derived(ACTION_LABELS[action] ?? "此操作");

  let password = $state("");
  let busy = $state(false);
  let error = $state("");
  let inputEl: HTMLInputElement | undefined = $state();

  function clearError() {
    if (error) error = "";
  }

  /** 取消：清空字段后仅回调，不发起任何 API 请求 */
  function cancel() {
    if (busy) return;
    password = "";
    onCancel();
  }

  async function confirm() {
    if (busy || !password) return;
    busy = true;
    error = "";
    try {
      const token = await api.requestSensitiveFallback(action, password);
      password = "";
      onAuthorized(token); // 令牌只交给重试动作，不落日志/DOM/分析事件
    } catch (e) {
      // 只展示后端业务提示（如「主密码不正确」），绝不回显输入内容
      error = typeof e === "string" && e.length > 0 ? e : "验证失败，请重试";
    } finally {
      busy = false;
    }
  }

  onMount(() => {
    inputEl?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") cancel();
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
      password = ""; // 卸载即清空，尽力缩短明文驻留
    };
  });
</script>

<div class="modal-backdrop sa-backdrop">
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div
    class="modal sa-modal"
    role="dialog"
    aria-modal="true"
    aria-label="身份确认"
    tabindex="-1"
    onclick={(e) => e.stopPropagation()}
  >
    <GlyphField seed={53} />
    <div class="modal-head">
      <h2>身份确认</h2>
      <button class="btn-icon" title="关闭" onclick={cancel}>
        <Icon name="x" size={15} />
      </button>
    </div>
    <p class="confirm-text">生物识别不可用或已取消。请输入主密码完成「{purpose}」的验证，通过后将自动继续。</p>
    <form class="sa-body" onsubmit={(e) => { e.preventDefault(); void confirm(); }}>
      <input
        bind:this={inputEl}
        bind:value={password}
        oninput={clearError}
        type="password"
        placeholder="主密码"
        autocomplete="off"
        disabled={busy}
        aria-label="主密码"
      />
      {#if error}
        <div class="sa-error" role="alert"><Icon name="alert" size={12} /><span>{error}</span></div>
      {/if}
      <div class="sa-row">
        <button class="btn-secondary" type="button" onclick={cancel} disabled={busy}>取消</button>
        <button class="btn-primary" type="submit" disabled={busy || !password}>
          {busy ? "验证中…" : "验证并继续"}
        </button>
      </div>
    </form>
  </div>
</div>

<style>
  /* 布局细节局部化；modal 骨架复用全局 .modal-backdrop/.modal/.modal-head/.btn-* */
  .sa-body {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .sa-body input {
    width: 100%;
    box-sizing: border-box;
  }
  .sa-error {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--danger, #e5484d);
  }
  .sa-row {
    display: flex;
    justify-content: flex-end;
    gap: 10px;
  }
</style>
