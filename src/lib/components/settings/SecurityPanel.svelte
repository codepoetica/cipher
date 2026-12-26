<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { prefersReducedMotion } from "svelte/motion";
  import { fade } from "svelte/transition";
  import { api } from "$lib/api";
  import { GateActions, gateErrorMessage, runProtectedAction } from "$lib/components/common/sensitive-action";
  import type { Settings } from "$lib/types";
  import Icon from "$lib/components/common/Icon.svelte";
  import StaticQR from "$lib/components/qr/StaticQR.svelte";
  import { writeClipboard } from "$lib/clipboard";
  import { isMobile } from "$lib/platform";

  let { settings }: { settings: Settings } = $props();

  let helloConfirm = $state(untrack(() => settings.hello_confirm));
  let mfaEnabled = $state(untrack(() => settings.mfa_enabled));
  /** V16：改密须先验证当前主密码（后端强制，错误密码计锁定退避） */
  let currentPassword = $state("");
  let newPassword = $state("");
  let confirm = $state("");
  let message = $state("");
  let recoveryLeft = $state(0);
  let newCodes: string[] = $state([]);
  let codesTimer: ReturnType<typeof setTimeout> | undefined;
  let clearArmed = $state(false);
  let helloConfirmDisableVerify = $state(false);
  let helloConfirmPassword = $state("");
  let helloConfirmPasswordError = $state("");
  /** V36：设备不支持生物确认时禁用开关（fail-closed，开启只会让操作全部失败） */
  let helloConfirmSupported = $state(true);
  let helloOn = $state(false);
  let recoveryQrOpen = $state(false);

  onMount(async () => {
    try {
      helloConfirmSupported = await api.helloConfirmSupported();
    } catch {
      helloConfirmSupported = true; // 探测失败不拦截，交由后端验证报错兜底
    }
    try {
      recoveryLeft = await api.recoveryRemaining();
    } catch {
      recoveryLeft = 0;
      message = "恢复码文件损坏，剩余数量未知";
    }
    try {
      helloOn = await api.helloEnabled();
    } catch {
      helloOn = false;
    }
  });

  async function saveSecuritySettings() {
    try {
      await runProtectedAction(GateActions.settingsSecurity, async (t) => {
        await api.setSettings({
          ...settings,
          hello_confirm: helloConfirm,
          mfa_enabled: mfaEnabled,
        }, t);
      });
      message = "设置已保存";
    } catch (e) {
      message = gateErrorMessage(e);
    }
  }

  async function changePassword() {
    if (!currentPassword) { message = "请输入当前主密码"; return; }
    if (newPassword.length < 8) { message = "新主密码至少 8 位"; return; }
    if (newPassword !== confirm) { message = "两次输入不一致"; return; }
    try {
      // 改密的在场确认生物失败时，回退确认换令牌仅重试一次
      const cur = currentPassword;
      await runProtectedAction(GateActions.changeMasterPassword, (t) =>
        api.changeMasterPassword(cur, newPassword, t));
      currentPassword = "";
      newPassword = "";
      confirm = "";
      message = "主密码已修改（生物解锁已重置，请重新启用）";
    } catch (e) {
      message = gateErrorMessage(e);
    }
  }

  async function generateCodes() {
    try {
      newCodes = await api.generateRecoveryCodes();
      recoveryLeft = newCodes.length;
      message = "已生成恢复码，请立即抄写保存";
    } catch (e) {
      message = String(e);
    }
  }

  async function copyAllCodes() {
    await writeClipboard(newCodes.join("\n"));
    message = "已复制全部恢复码（剪贴板将自动清除）";
    clearTimeout(codesTimer);
    // F32：与密码复制路径一致，按设置秒数自动清除剪贴板
    if (settings.clipboard_clear_seconds > 0) {
      codesTimer = setTimeout(async () => {
        await writeClipboard("");
      }, settings.clipboard_clear_seconds * 1000);
    }
  }

  async function clearCodes() {
    if (!clearArmed) {
      clearArmed = true;
      message = "再次点击「确认作废」将删除全部恢复码";
      return;
    }
    await api.recoveryClear();
    recoveryLeft = 0;
    clearArmed = false;
    newCodes = [];
    message = "已作废全部恢复码";
  }

  async function toggleHello() {
    try {
      if (helloOn) {
        await api.helloDisable();
        helloOn = false;
        // 双重验证依赖生物识别，生物识别关闭时联动关闭 MFA
        if (mfaEnabled) {
          mfaEnabled = false;
          void saveSecuritySettings();
        }
        message = "已关闭生物识别解锁";
      } else {
        await api.helloSetup();
        helloOn = true;
        message = "已启用生物识别解锁（Windows Hello / Touch ID），下次可用指纹或系统密码解锁";
      }
    } catch (e) {
      message = String(e);
    }
  }

  /** 双重验证开关：开启需生物识别已启用 + 验证当前身份 */
  async function toggleMfa() {
    if (mfaEnabled) {
      // 关闭：直接生效
      mfaEnabled = false;
      message = "已关闭双重验证解锁";
      void saveSecuritySettings();
      return;
    }
    if (!helloOn) {
      message = "请先启用生物识别解锁，双重验证以生物识别为第二因素";
      return;
    }
    try {
      await api.helloVerify("验证身份以开启双重验证解锁");
      mfaEnabled = true;
      message = "已开启双重验证解锁：需主密码 + 生物识别";
      void saveSecuritySettings();
    } catch {
      // 用户取消生物验证，不开启
    }
  }

  /** 关闭「显示密码需确认」时需验证身份 */
  async function handleHelloConfirmClick(e: Event) {
    e.preventDefault();
    if (!helloConfirmSupported) return; // V36：无设备平台不允许开启
    if (helloConfirm) {
      // 已开启 → 关闭，需验证身份
      if (helloOn) {
        try {
          await api.helloVerify("确认身份以关闭「显示密码需确认」");
          helloConfirm = false;
          void saveSecuritySettings();
        } catch {
          // 用户取消验证
        }
      } else {
        // 无生物识别，弹主密码验证
        helloConfirmDisableVerify = true;
        helloConfirmPassword = "";
        helloConfirmPasswordError = "";
      }
    } else {
      // 已关闭 → 打开，直接生效
      helloConfirm = true;
      void saveSecuritySettings();
    }
  }

  async function submitHelloConfirmPassword() {
    if (!helloConfirmPassword) {
      helloConfirmPasswordError = "请输入主密码";
      return;
    }
    try {
      await api.verifyMasterPassword(helloConfirmPassword);
      helloConfirmPassword = "";
      helloConfirmDisableVerify = false;
      helloConfirm = false;
      void saveSecuritySettings();
    } catch (e) {
      helloConfirmPasswordError = String(e);
    }
  }
</script>

<section aria-labelledby="security-heading">
  <div class="set-block">
    <div class="set-title" id="security-heading"><Icon name="lock" size={13} /> 安全</div>
    <label class="field">当前主密码
      <input type="password" bind:value={currentPassword} placeholder="当前主密码" autocomplete="current-password" />
    </label>
    <label class="field">新主密码（≥8 位）
      <input type="password" bind:value={newPassword} placeholder="新主密码（≥8 位）" autocomplete="new-password" />
    </label>
    <label class="field">确认新主密码
      <input type="password" bind:value={confirm} placeholder="确认新主密码" autocomplete="new-password" />
    </label>
    <button class="btn-primary" onclick={changePassword}>修改主密码</button>

    <div class="field">紧急恢复码
      <div class="row">
        <button class="btn-secondary" onclick={generateCodes}>生成恢复码…</button>
        {#if recoveryLeft > 0}
          <span class="totp-feedback">已有 {recoveryLeft} 个未使用恢复码，作废后才可重新生成</span>
          <button class="btn-danger" onclick={clearCodes}>{clearArmed ? "确认作废" : "作废全部恢复码"}</button>
        {/if}
      </div>
      {#if recoveryLeft === 0}
        <div class="recovery-warn">
          ⚠ 未生成恢复码，主密码遗忘将无法找回——请立即生成并妥善保存。
        </div>
      {/if}
      <span class="hint">
        主密码遗忘时可用恢复码重置密码。当前剩余 {recoveryLeft} 个未使用，每个恢复码仅可使用一次。
      </span>
    </div>
    {#if newCodes.length > 0}
      <div class="recovery-box">
        <div class="recovery-warn">⚠ 请立即抄写并妥善保存，关闭后将无法再次查看！</div>
        <div class="recovery-codes">
          {#each newCodes as c}
            <div class="recovery-code">{c}</div>
          {/each}
        </div>
        <div class="row">
          <button class="btn-secondary" onclick={copyAllCodes}>复制全部</button>
          <button class="btn-secondary" onclick={() => (recoveryQrOpen = true)}>显示二维码</button>
          <button class="btn-primary" onclick={() => (newCodes = [])}>我已保存</button>
        </div>
      </div>
    {/if}

    <div class="field">生物识别解锁
      <div class="row">
        <button class="btn-secondary" onclick={toggleHello}>
          {helloOn ? "关闭生物识别解锁" : "启用生物识别解锁"}
        </button>
      </div>
      <span class="hint">启用后可用指纹或系统密码解锁（Windows Hello / Touch ID），无需输入主密码；主密码仍用于导出备份和恢复。</span>
    </div>

    <div class="field">双重验证解锁
      <div class="row">
        <button class="btn-secondary" onclick={toggleMfa} disabled={!helloOn && !mfaEnabled}>
          {mfaEnabled ? "关闭双重验证解锁" : "开启双重验证解锁"}
        </button>
      </div>
      <span class="hint">开启后解锁需同时验证主密码与生物识别；{helloOn ? "开启时需验证当前身份" : "需先启用生物识别解锁"}</span>
    </div>

    {#if !isMobile}
      <label class="check-row">
        <input type="checkbox" checked={helloConfirm} disabled={!helloConfirmSupported} onclick={(e) => void handleHelloConfirmClick(e)} />
        <span class="check-text">
          <span class="check-title">显示密码需确认</span>
          <span class="check-desc">
            {helloConfirmSupported
              ? "点击「显示密码」时先通过生物识别验证身份"
              : "此设备不支持生物验证（需要 Touch ID / Windows Hello），无法开启"}
          </span>
        </span>
      </label>
    {/if}
  </div>
</section>
{#if message}<div class="settings-message" role="status" aria-live="polite">{message}</div>{/if}

{#if recoveryQrOpen && newCodes.length > 0}
  <StaticQR
    text={newCodes.join("\n")}
    title="恢复码二维码"
    hint="用手机相机扫描即可读取恢复码文本（每行一个）。恢复码可重置保险库访问权，请妥善保管，勿公开传播。"
    onclose={() => (recoveryQrOpen = false)}
  />
{/if}
{#if helloConfirmDisableVerify}
  <div class="modal-backdrop" out:fade={{ duration: prefersReducedMotion.current ? 0 : 150 }}>
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="modal" onclick={(e) => e.stopPropagation()}>
      <div class="modal-head">
        <h2>输入主密码</h2>
        <button class="btn-icon" title="关闭" onclick={() => (helloConfirmDisableVerify = false)}><Icon name="x" size={15} /></button>
      </div>
      <p class="hint">关闭「显示密码需确认」需要验证主密码</p>
      <label class="field">
        <input type="password" bind:value={helloConfirmPassword} placeholder="主密码" onkeydown={(e) => { if (e.key === "Enter") submitHelloConfirmPassword(); }} />
      </label>
      {#if helloConfirmPasswordError}<div class="error-badge"><Icon name="alert" size={12} /><span>{helloConfirmPasswordError}</span></div>{/if}
      <div class="row">
        <button class="btn-primary" onclick={submitHelloConfirmPassword}>确认</button>
        <button class="btn-secondary" onclick={() => (helloConfirmDisableVerify = false)}>取消</button>
      </div>
    </div>
  </div>
{/if}
