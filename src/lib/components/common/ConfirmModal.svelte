<script lang="ts">
  import { onMount } from "svelte";
  import { prefersReducedMotion } from "svelte/motion";
  import { fade } from "svelte/transition";
  import Icon from "$lib/components/common/Icon.svelte";

  let { title, message, confirmText = "删除", onConfirm, onCancel }: {
    title: string;
    message: string;
    confirmText?: string;
    onConfirm: () => void;
    onCancel: () => void;
  } = $props();

  let cancelBtn: HTMLButtonElement | undefined;

  onMount(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onCancel();
    };
    window.addEventListener("keydown", onKey);
    cancelBtn?.focus();
    return () => window.removeEventListener("keydown", onKey);
  });
</script>

<div class="modal-backdrop" out:fade={{ duration: prefersReducedMotion.current ? 0 : 150 }}>
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="modal" onclick={(e) => e.stopPropagation()}>
    <div class="modal-head">
      <h2>{title}</h2>
      <button class="btn-icon" title="关闭" onclick={onCancel}><Icon name="x" size={15} /></button>
    </div>
    <p class="confirm-text">{message}</p>
    <div class="row">
      <button class="btn-secondary" bind:this={cancelBtn} onclick={onCancel}>取消</button>
      <button class="btn-danger-solid" onclick={onConfirm}>{confirmText}</button>
    </div>
  </div>
</div>
