<script lang="ts">
  import { prefersReducedMotion } from "svelte/motion";
  import { fade } from "svelte/transition";
  import Icon from "$lib/components/common/Icon.svelte";
  let step = $state(0);
  let { onclose }: { onclose: () => void } = $props();

  const steps = [
    {
      icon: "shield",
      title: "欢迎使用密语 · Cipher",
      desc: "本地加密、离线、无云——你的密码只属于你。所有数据用主密码加密后存储在本机，不会上传任何服务器。",
    },
    {
      icon: "lock",
      title: "三重安全防线",
      desc: "连错 5 次自动锁定退避；保险库每日自动加密备份（保留 10 份）；密码可追溯历史版本，随时回查。",
    },
    {
      icon: "keyboard",
      title: "快捷键上手",
      desc: "Ctrl+Shift+Space 全局唤起 · Ctrl+F 搜索 · Ctrl+N 新建 · ↑↓ 选择 · Enter 编辑 · Esc 关闭弹窗",
    },
  ];

  function next() {
    if (step < steps.length - 1) {
      step += 1;
    } else {
      finish();
    }
  }

  function skip() {
    finish();
  }

  function finish() {
    try {
      localStorage.setItem("cipher.onboarding.v1", "done");
    } catch {
      // 忽略存储失败，仅本次会话不显示
    }
    onclose();
  }
</script>

<div class="modal-backdrop" out:fade={{ duration: prefersReducedMotion.current ? 0 : 150 }}>
  <div class="modal onboarding" role="dialog" aria-modal="true" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.stopPropagation()}>
    <div class="onboarding-step">
      <div class="onboarding-icon"><Icon name={steps[step].icon} size={40} /></div>
      <h2>{steps[step].title}</h2>
      <p>{steps[step].desc}</p>
    </div>
    <div class="onboarding-footer">
      <div class="dots" aria-label={`第 ${step + 1} 步，共 3 步`}>
        {#each steps as _, i}
          <span class="dot" class:active={i === step}></span>
        {/each}
      </div>
      <div class="actions">
        <button class="ghost" onclick={skip}>跳过</button>
        <button class="primary" onclick={next}>
          {step === steps.length - 1 ? "开始使用" : "下一步"}
        </button>
      </div>
    </div>
  </div>
</div>

<style>
  .onboarding {
    width: 440px;
    text-align: center;
    padding: 40px 36px 28px;
  }
  .onboarding-step {
    min-height: 180px;
  }
  .onboarding-icon {
    width: 64px;
    height: 64px;
    margin: 0 auto 18px;
    border-radius: 20px;
    background: var(--accent-soft, rgba(99, 102, 241, 0.14));
    color: var(--accent-text);
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 28px;
    font-weight: 700;
    text-transform: uppercase;
  }
  h2 {
    margin: 0 0 12px;
    font-size: 18px;
    font-weight: 300;
    letter-spacing: 0.16em;
    background: linear-gradient(120deg, var(--text) 30%, var(--accent) 130%);
    -webkit-background-clip: text;
    background-clip: text;
    color: transparent;
  }
  p {
    margin: 0;
    font-size: 14px;
    line-height: 1.7;
    color: var(--text-secondary);
  }
  .onboarding-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-top: 28px;
  }
  .dots {
    display: flex;
    gap: 6px;
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--border);
    transition: background-color 0.2s;
  }
  .dot.active {
    background: var(--accent);
    width: 20px;
    border-radius: 4px;
  }
  .actions {
    display: flex;
    gap: 10px;
  }
  .ghost {
    background: transparent;
    border: 1px solid var(--border);
    color: var(--text-secondary);
    padding: 8px 16px;
    border-radius: 8px;
    cursor: pointer;
  }
  .ghost:hover {
    border-color: var(--border-hover);
    color: var(--text);
  }
  .primary {
    background: var(--accent);
    color: #fff;
    border: none;
    padding: 8px 18px;
    border-radius: 8px;
    cursor: pointer;
    font-weight: 600;
  }
  .primary:hover {
    opacity: 0.9;
  }
</style>
