<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "$lib/api";
  import Icon from "$lib/components/common/Icon.svelte";

  let autoStart = $state(false);
  let autoStartBusy = $state(false);
  let autoStartHint = $state("");
  let message = $state("");

  onMount(() => {
    void (async () => {
      try {
        autoStart = await api.autostartEnabled();
      } catch {
        autoStart = false;
      }
      autoStartHint = autoStart ? "已开启：登录系统后自动启动" : "未开启";
    })();
  });

  async function toggleAutoStart() {
    autoStartBusy = true;
    try {
      await api.autostartSet(autoStart);
      autoStartHint = autoStart ? "已开启：登录系统后自动启动" : "未开启";
      message = autoStart ? "已开启开机自启" : "已关闭开机自启";
    } catch (e) {
      autoStart = !autoStart; // 回滚开关
      autoStartHint = "未开启";
      message = String(e);
    } finally {
      autoStartBusy = false;
    }
  }
</script>

<section aria-labelledby="system-heading">
  <div class="set-block">
    <div class="set-title" id="system-heading"><Icon name="settings" size={13} /> 系统</div>
    <label class="check-row">
      <input type="checkbox" bind:checked={autoStart} onchange={toggleAutoStart} disabled={autoStartBusy} />
      <span class="check-text">
        <span class="check-title">开机自启</span>
        <span class="check-desc">{autoStartHint}</span>
      </span>
    </label>
    <span class="hint">登录系统后自动启动并在后台常驻（Windows / macOS）。需使用安装版，开发模式暂不支持。</span>
  </div>
</section>
{#if message}<div class="settings-message" role="status" aria-live="polite">{message}</div>{/if}
