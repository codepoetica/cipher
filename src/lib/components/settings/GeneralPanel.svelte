<script lang="ts">
  import { untrack } from "svelte";
  import { api } from "$lib/api";
  import { GateActions, gateErrorMessage, runProtectedAction } from "$lib/components/common/sensitive-action";
  import type { Settings } from "$lib/types";
  import Icon from "$lib/components/common/Icon.svelte";
  import { isMobile } from "$lib/platform";

  let { settings }: { settings: Settings } = $props();

  let autoLock = $state(untrack(() => settings.auto_lock_minutes));
  let clipboardClear = $state(untrack(() => settings.clipboard_clear_seconds));
  let blurLock = $state(untrack(() => settings.blur_lock_seconds));
  let rotation = $state(untrack(() => settings.password_rotation_days));
  let compactList = $state(untrack(() => settings.compact_list));
  let gameBehavior = $state(untrack(() => settings.game_behavior ?? true));
  let privacyBlur = $state(untrack(() => settings.privacy_blur));
  let captureProtect = $state(untrack(() => settings.capture_protect));
  let clipboardProtect = $state(untrack(() => settings.clipboard_protect));
  let proxyUrl = $state(untrack(() => settings.proxy_url));
  let message = $state("");

  /** 防剪贴板历史仅 Windows 有效，其他平台隐藏开关 */
  const isWindows = navigator.platform.startsWith("Win");
  /** 快捷键修饰键：macOS 显示 ⌘，其余显示 Ctrl */
  const mod = /Mac/i.test(navigator.platform) ? "⌘" : "Ctrl";

  async function applyClipboardProtect() {
    try {
      // 生物验证失败走主密码回退确认（仅重试一次）
      await runProtectedAction(GateActions.settingsClipboard, (t) => api.setClipboardProtect(clipboardProtect, t));
      message = clipboardProtect ? "已关闭系统剪贴板历史" : "已恢复系统剪贴板历史";
    } catch (e) {
      clipboardProtect = !clipboardProtect; // 回滚开关
      message = gateErrorMessage(e); // 剥掉内部 [biometric] 标记再展示
    }
    void saveSettings();
  }

  async function saveSettings() {
    try {
      // 降级方向会触发后端 settings_security 门，生物失败时回退确认后仅重试一次
      await runProtectedAction(GateActions.settingsSecurity, async (t) => {
        await api.setSettings({
          ...settings,
          auto_lock_minutes: autoLock,
          clipboard_clear_seconds: clipboardClear,
          password_rotation_days: rotation,
          compact_list: compactList,
          game_behavior: gameBehavior,
          privacy_blur: privacyBlur,
          proxy_url: proxyUrl,
          capture_protect: captureProtect,
          clipboard_protect: clipboardProtect,
          blur_lock_seconds: blurLock,
        }, t);
      });
      message = "设置已保存";
    } catch (e) {
      message = gateErrorMessage(e);
    }
  }
</script>

<section aria-labelledby="general-heading">
  <div class="set-block">
    <div class="set-title" id="general-heading"><Icon name="sliders" size={14} /> 常规</div>
    <div class="set-grid">
      <div class="field">
        <label for="gp-auto-lock">自动锁定（分钟）</label>
        <input id="gp-auto-lock" type="number" inputmode="numeric" min="0" bind:value={autoLock} aria-describedby="gp-auto-lock-hint" />
        <p class="field-hint" id="gp-auto-lock-hint">超过该时长无操作自动锁定保险库，0 = 不锁定</p>
      </div>
      <div class="field">
        <label for="gp-clip-clear">剪贴板自动清除（秒）</label>
        <input id="gp-clip-clear" type="number" inputmode="numeric" min="0" bind:value={clipboardClear} aria-describedby="gp-clip-clear-hint" />
        <p class="field-hint" id="gp-clip-clear-hint">复制密码后经过该秒数自动清空剪贴板</p>
      </div>
      <div class="field">
        <label for="gp-blur-lock">失焦自动锁定（秒）</label>
        <input id="gp-blur-lock" type="number" inputmode="numeric" min="0" bind:value={blurLock} aria-describedby="gp-blur-lock-hint" />
        <p class="field-hint" id="gp-blur-lock-hint">窗口失去焦点后经过该秒数自动锁定，0 = 禁用</p>
      </div>
      <div class="field">
        <label for="gp-rotation">密码到期（天）</label>
        <input id="gp-rotation" type="number" inputmode="numeric" min="0" bind:value={rotation} aria-describedby="gp-rotation-hint" />
        <p class="field-hint" id="gp-rotation-hint">超过该天数未换密码即提醒，0 = 关闭提醒</p>
      </div>
    </div>
  </div>

  <div class="set-block">
    <div class="set-title">行为</div>
    <label class="check-row">
      <input type="checkbox" bind:checked={compactList} onchange={() => void saveSettings()} />
      <span class="check-text">
        <span class="check-title">紧凑列表</span>
        <span class="check-desc">条目列表使用紧凑模式，一屏展示更多</span>
      </span>
    </label>
    <label class="check-row">
      <input id="game-behavior" type="checkbox" bind:checked={gameBehavior} onchange={() => void saveSettings()} />
      <span class="check-text">
        <span class="check-title">宠物生活感</span>
        <span class="check-desc">空闲小动作与关键时刻气泡示意</span>
      </span>
    </label>
    {#if !isMobile}
      <label class="check-row">
        <input type="checkbox" bind:checked={privacyBlur} onchange={() => void saveSettings()} />
        <span class="check-text">
          <span class="check-title">防窥模式</span>
          <span class="check-desc">窗口失焦时自动隐藏所有密码，不提示</span>
        </span>
      </label>
    {/if}
    {#if !isMobile}
      <label class="check-row">
        <input type="checkbox" bind:checked={captureProtect} onchange={() => void saveSettings()} />
        <span class="check-text">
          <span class="check-title">防截屏</span>
          <span class="check-desc">截图、录屏、远程桌面采集不到窗口内容（Windows / macOS）</span>
        </span>
      </label>
    {/if}
    {#if isWindows}
      <label class="check-row">
        <input type="checkbox" bind:checked={clipboardProtect} onchange={() => void applyClipboardProtect()} />
        <span class="check-text">
          <span class="check-title">防剪贴板历史（Windows）</span>
          <span class="check-desc">关闭系统剪贴板历史与云剪贴板，复制密码不留系统记录</span>
        </span>
      </label>
    {/if}
    <label class="field">泄露检测代理
      <input type="text" bind:value={proxyUrl} placeholder="如 http://127.0.0.1:6152（留空=直连）" class="input-mono" />
    </label>
    <button class="btn-primary" onclick={saveSettings}>保存设置</button>
  </div>

  <div class="set-block">
    <div class="set-title"><Icon name="command" size={13} /> 快捷键</div>
    <div class="shortcut-row"><span><kbd>{mod}</kbd> + <kbd>F</kbd> 或 <kbd>{mod}</kbd> + <kbd>K</kbd></span><span class="shortcut-desc">聚焦搜索</span></div>
    <div class="shortcut-row"><span><kbd>{mod}</kbd> + <kbd>,</kbd></span><span class="shortcut-desc">打开设置</span></div>
    <div class="shortcut-row"><span><kbd>{mod}</kbd> + <kbd>R</kbd></span><span class="shortcut-desc">刷新列表</span></div>
    <div class="shortcut-row"><span><kbd>{mod}</kbd> + 点击卡片</span><span class="shortcut-desc">多选条目</span></div>
    <div class="shortcut-row"><span><kbd>Enter</kbd> / <kbd>空格</kbd></span><span class="shortcut-desc">打开所选条目</span></div>
    <span class="hint">{mod} 在 macOS 为 ⌘，Windows / Linux 为 Ctrl。</span>
  </div>
</section>
{#if message}<div class="settings-message" role="status" aria-live="polite">{message}</div>{/if}
