<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "$lib/api";
  import Icon from "$lib/components/common/Icon.svelte";
  import Logo from "$lib/components/common/Logo.svelte";
  import { estimateStrength } from "$lib/password-strength";
  import {
    groupRecoveryCode,
    invalidRecoveryChars,
    normalizeRecoveryCode,
    RECOVERY_CODE_LEN,
  } from "$lib/recovery-input";

  let { onUnlocked, manualLock = false, onOpenGenerator }: { onUnlocked: () => void; manualLock?: boolean; onOpenGenerator?: () => void } = $props();

  let mode: "create" | "unlock" | "recover" = $state("create");
  let ready = $state(false);
  let password = $state("");
  let confirm = $state("");
  let error = $state("");
  /** Task 3：非阻塞解锁阶段反馈——verifying=校验凭据（输入/本地校验/MFA 密码+生物），
   * decrypting=保险库派生与解密进行中；idle=空闲。等待期间输入与「取消/切换」保持可用。 */
  let unlockStage = $state<"idle" | "verifying" | "decrypting">("idle");
  let busy = $derived(unlockStage !== "idle");
  const busyLabel = $derived(
    unlockStage === "verifying" ? "正在验证凭据…" : "正在解锁保险库…",
  );
  /** 代际守卫：等待期间用户可随时切走（取消）；迟到的请求结果一律作废 */
  let stageGen = 0;
  function beginStage(stage: "verifying" | "decrypting"): number {
    unlockStage = stage;
    return ++stageGen;
  }
  function stageActive(gen: number): boolean {
    return gen === stageGen;
  }
  /** 等待中主动取消（切换模式）：作废在途请求并立刻释放非阻塞状态 */
  function cancelInFlight() {
    if (!busy) return;
    stageGen++;
    unlockStage = "idle";
  }
  let failedAttempts = $state(0);
  let lockoutRemaining = $state(0);
  let remainingAttempts = $state(5);
  let tickTimer: ReturnType<typeof setInterval> | undefined;
  let helloReady = $state(false);
  let mfaEnabled = $state(false);
  let recoveryCodeRaw = $state("");
  /** F33：恢复码输入默认掩码，防肩窥/录屏；显示时用真实文本以便核对（值始终是明文 state，
   *  仅控制 input 的 type 呈现——显示隐藏只影响肉眼可读性，不引入第二份明文）。
   *  主密码输入同样提供显隐切换（pages/unlock.md password-toggle）。 */
  let recoveryVisible = $state(false);
  let passwordVisible = $state(false);
  const recoveryCodeClean = $derived(normalizeRecoveryCode(recoveryCodeRaw));
  const recoveryCodeDisplay = $derived(groupRecoveryCode(recoveryCodeClean));
  const recoveryBadChars = $derived(invalidRecoveryChars(recoveryCodeRaw));
  let recoveryPassword = $state("");
  let recoveryConfirm = $state("");

  /** 3.7 输入时清除错误提示（含失败次数徽章；锁定倒计时由后端计数，下次提交会刷新） */
  function clearError() {
    error = "";
    failedAttempts = 0;
  }

  function formatLockout(seconds: number): string {
    if (seconds <= 0) return "";
    const m = Math.floor(seconds / 60);
    const s = seconds % 60;
    return m > 0 ? `${m} 分 ${s} 秒` : `${s} 秒`;
  }

  async function refreshStatus() {
    try {
      const s = await api.unlockStatus();
      failedAttempts = s.failed_attempts;
      lockoutRemaining = s.remaining_seconds;
      remainingAttempts = s.remaining_attempts;
    } catch {
      // 状态查询失败不影响解锁
    }
    try {
      helloReady = await api.helloEnabled();
    } catch {
      helloReady = false;
    }
    try {
      mfaEnabled = (await api.getSettings()).mfa_enabled;
    } catch {
      mfaEnabled = false;
    }
  }

  onMount(() => {
    void (async () => {
      mode = (await api.hasVault()) ? "unlock" : "create";
      await refreshStatus();
      // 状态就绪后再展示表单，避免已有保险库时闪现「创建主密码」界面
      ready = true;
      // 如果已启用生物识别且非手动锁定且未开 MFA，自动弹出 Touch ID / Windows Hello
      // （MFA 下生物识别单独不足，须走主密码 + 生物识别）
      if (!manualLock && helloReady && !mfaEnabled && mode === "unlock") {
        await helloUnlock();
      }
    })();
    tickTimer = setInterval(() => {
      if (lockoutRemaining > 0) {
        lockoutRemaining -= 1;
        if (lockoutRemaining === 0) void refreshStatus();
      }
    }, 1000);
    return () => clearInterval(tickTimer);
  });

  async function submit() {
    if (busy || lockoutRemaining > 0) return;
    error = "";
    const gen = beginStage("verifying"); // 提交即时反馈；期间输入与取消不被锁死
    try {
      if (mode === "create") {
        if (password.length < 8) {
          error = "主密码至少 8 位，建议 12 位以上并含大小写字母和数字";
          return;
        }
        if (password !== confirm) {
          error = "两次输入不一致";
          return;
        }
        // 强度门槛：至少「一般」（score ≥ 2），弱密码不允许作为主密码
        const s = estimateStrength(password);
        if (s.score < 2) {
          error = `主密码强度不足（当前：${s.label}），请混入大小写字母、数字和符号`;
          return;
        }
        if (!stageActive(gen)) return;
        unlockStage = "decrypting"; // 整库密钥派生 + 加密落盘
        await api.createVault(password);
      } else if (mfaEnabled) {
        // MFA：密码校验与生物识别都在该调用内完成——整个等待期保持「正在验证凭据」
        await api.unlockMfa(password);
      } else {
        if (!stageActive(gen)) return;
        unlockStage = "decrypting"; // Argon2 校验与解密均在此调用内
        await api.unlock(password);
      }
      if (!stageActive(gen)) return; // 等待中被取消：迟到结果作废
      onUnlocked();
    } catch (e) {
      if (!stageActive(gen)) return;
      error = String(e);
      await refreshStatus();
      if (failedAttempts > 0 && lockoutRemaining === 0) error = "";
    } finally {
      if (stageActive(gen)) unlockStage = "idle";
    }
  }

  async function helloUnlock() {
    if (busy || lockoutRemaining > 0) return;
    error = "";
    const gen = beginStage("decrypting"); // 系统生物框属凭据确认，命令返回即解密收尾
    try {
      await api.helloUnlock();
      if (!stageActive(gen)) return;
      onUnlocked();
    } catch (e) {
      if (!stageActive(gen)) return;
      error = String(e);
    } finally {
      if (stageActive(gen)) unlockStage = "idle";
    }
  }

  async function submitRecover() {
    if (busy) return;
    const code = recoveryCodeClean;
    if (!code) {
      error = "请输入恢复码";
      return;
    }
    if (code.length !== RECOVERY_CODE_LEN) {
      error = `恢复码应为 ${RECOVERY_CODE_LEN} 位`;
      return;
    }
    if (recoveryBadChars.length > 0) {
      error = `恢复码含无效字符：${recoveryBadChars.join(" ")}`;
      return;
    }
    if (recoveryPassword.length < 8) {
      error = "新主密码至少 8 位";
      return;
    }
    if (recoveryPassword !== recoveryConfirm) {
      error = "两次输入不一致";
      return;
    }
    error = "";
    const gen = beginStage("verifying");
    try {
      unlockStage = "decrypting"; // 恢复码派生 + 重加密
      await api.recoverVault(code, recoveryPassword);
      if (!stageActive(gen)) return;
      onUnlocked();
    } catch (e) {
      if (!stageActive(gen)) return;
      error = String(e);
    } finally {
      if (stageActive(gen)) unlockStage = "idle";
    }
  }

  function backToUnlock() {
    cancelInFlight(); // 允许在等待中反悔回退，迟到的结果随之作废
    mode = "unlock";
    error = "";
    password = "";
    failedAttempts = 0;
  }
</script>

<div class="unlock">
  <div class="brand">
    <div class="logo-stage">
      <div class="logo"><Logo size={52} showWord={false} /></div>
    </div>
    <h1 class="wordmark-line">
      <span class="cn">密语</span>
      <span class="dot" aria-hidden="true"></span>
      <span class="en">CIPHER</span>
    </h1>
    <p class="unlock-tagline">本地加密 · 全程离线</p>
  </div>
  {#if ready}
  <form
    onsubmit={(e) => {
      e.preventDefault();
      if (mode === "recover") void submitRecover();
      else void submit();
    }}
  >
    {#if mode === "create"}
      <p class="subtitle">创建主密码开始使用</p>
      <input type="password" bind:value={password} oninput={clearError} placeholder="主密码（≥8 位）" />
      <input type="password" bind:value={confirm} oninput={clearError} placeholder="确认主密码" />
    {:else if mode === "recover"}
      <p class="subtitle">使用恢复码重置主密码</p>
      <div class="recover-warn">若已忘记原主密码，原加密数据将无法解密，重置后将创建新的空保险库（仅恢复访问权）。</div>
      <div class="recover-input-wrap">
        <input
          type={recoveryVisible ? "text" : "password"}
          bind:value={recoveryCodeRaw}
          placeholder="XXXX XXXX XXXX XXXX"
          autocomplete="off"
          autocapitalize="characters"
          spellcheck="false"
          oninput={clearError}
        />
        <button
          class="btn-ghost btn-icon recover-toggle"
          type="button"
          title={recoveryVisible ? "隐藏恢复码" : "显示恢复码"}
          aria-label={recoveryVisible ? "隐藏恢复码" : "显示恢复码"}
          onclick={() => (recoveryVisible = !recoveryVisible)}
        >
          <Icon name={recoveryVisible ? "eye-off" : "eye"} size={14} />
        </button>
      </div>
      {#if recoveryCodeClean.length > 0}
        <div class="hint" class:error={recoveryBadChars.length > 0}>
          {recoveryCodeDisplay}
          <span class="totp-feedback">
            {recoveryCodeClean.length}/{RECOVERY_CODE_LEN}{recoveryBadChars.length > 0
              ? ` · 无效字符：${recoveryBadChars.join(" ")}`
              : ""}
          </span>
        </div>
      {/if}
      <input type="password" bind:value={recoveryPassword} oninput={clearError} placeholder="新主密码（≥8 位）" />
      <input type="password" bind:value={recoveryConfirm} oninput={clearError} placeholder="确认新主密码" />
    {:else}
      <div class="recover-input-wrap">
        <input
          type={passwordVisible ? "text" : "password"}
          bind:value={password}
          oninput={clearError}
          placeholder="请输入主密码解锁"
        />
        <button
          class="btn-ghost btn-icon recover-toggle"
          type="button"
          title={passwordVisible ? "隐藏主密码" : "显示主密码"}
          aria-label={passwordVisible ? "隐藏主密码" : "显示主密码"}
          aria-pressed={passwordVisible}
          onclick={() => (passwordVisible = !passwordVisible)}
        >
          <Icon name={passwordVisible ? "eye-off" : "eye"} size={14} />
        </button>
      </div>
      {#if mfaEnabled}
        <p class="mfa-hint">已开启双重验证：输入主密码后需完成生物识别（Touch ID / Windows Hello）</p>
      {/if}
    {/if}
    {#if failedAttempts > 0 && lockoutRemaining === 0}
      <div class="error-badge" role="alert"><Icon name="alert" size={12} /><span>密码错误（第 {failedAttempts} 次失败，连续 {remainingAttempts} 次将锁定）</span></div>
    {/if}
    {#if error}<div class="error-badge" role="alert"><Icon name="alert" size={12} /><span>{error}</span></div>{/if}
    {#if lockoutRemaining > 0}
      <div class="error-badge" role="alert"><Icon name="clock" size={12} /><span>尝试次数过多，请 {formatLockout(lockoutRemaining)} 后再试</span></div>
    {/if}
    {#if mode === "recover"}
      <button class="btn-primary" type="submit" disabled={busy || lockoutRemaining > 0}>
        {busy ? "重置中…" : "重置主密码并解锁"}
      </button>
      <!-- 等待中保持可点（取消）：代际守卫保证迟到的恢复结果作废 -->
      <button class="btn-ghost" type="button" onclick={backToUnlock}>返回解锁</button>
    {:else}
      <button class="btn-primary" type="submit" disabled={busy || lockoutRemaining > 0}>
        {busy
          ? (unlockStage === "verifying"
              ? "验证中…"
              : mode === "create" ? "创建中…" : "解锁中…")
          : mode === "create" ? "创建并解锁" : mfaEnabled ? "双重验证解锁" : "解锁"}
      </button>
    {/if}
    {#if mode === "unlock" && helloReady && !mfaEnabled}
      <button
        class="btn-secondary"
        type="button"
        onclick={helloUnlock}
        disabled={busy || lockoutRemaining > 0}
      >
        使用生物识别解锁
      </button>
    {/if}
    {#if mode === "unlock"}
      <button class="btn-ghost" type="button" onclick={() => { cancelInFlight(); mode = "recover"; error = ""; }}>
        忘记主密码？使用恢复码重置
      </button>
    {/if}
    {#if mode !== "recover"}
      <!-- 锁定/创建态也可用：生成是纯本地算法，不涉保险库；存入经页面级锁定弹窗续接（spec ②） -->
      <button class="btn-ghost" type="button" onclick={() => onOpenGenerator?.()}>
        密码生成器
      </button>
    {/if}
  </form>
  {:else}
    <div class="unlock-pending" role="status">
      <div class="spinner"></div>
      <p>正在准备…</p>
    </div>
  {/if}
  {#if busy}
    <!-- 非阻塞阶段反馈：生物识别通过后仍在解密（Argon2 1~2s），避免"验证后静默等待"的卡顿感；
         提示只读展示进度语义，不锁死输入与取消控件 -->
    <div class="unlock-loading" role="status">
      <div class="spinner"></div>
      <p>{busyLabel}</p>
    </div>
  {/if}
</div>
