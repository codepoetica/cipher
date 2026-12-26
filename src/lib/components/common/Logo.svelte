<script lang="ts">
  let {
    size = 40,
    showWord = true,
    showEn = true,
  }: {
    /** 图标边长（px） */
    size?: number;
    /** 是否显示「密语 CIPHER」文字块 */
    showWord?: boolean;
    /** 是否显示 CIPHER 英文副标（关掉后只留 seal + 「密语」） */
    showEn?: boolean;
  } = $props();
</script>

<div class="logo-word" style="--logo-size: {size}px">
  <!-- 图标：密码转盘环 + 解构「密」字笔画（宀·山·心） -->
  <svg
    class="seal"
    width={size}
    height={size}
    viewBox="0 0 64 64"
    fill="none"
    xmlns="http://www.w3.org/2000/svg"
  >
    <defs>
      <linearGradient id="seal-grad" x1="8" y1="8" x2="56" y2="56" gradientUnits="userSpaceOnUse">
        <stop offset="0" stop-color="var(--accent)" />
        <stop offset="0.55" stop-color="var(--accent-hover)" />
        <stop offset="1" stop-color="var(--seal-deep, #7c3aed)" />
      </linearGradient>
    </defs>

    <!-- 密码转盘环：细圆环 + 缺口（保险柜转盘隐喻），缺口朝右上 -->
    <circle
      cx="32"
      cy="32"
      r="27.5"
      stroke="url(#seal-grad)"
      stroke-width="2"
      stroke-linecap="round"
      stroke-dasharray="150 22.8"
      transform="rotate(-55 32 32)"
      opacity="0.9"
    />

    <!-- 缺口刻度点（转盘指针） -->
    <circle cx="52.5" cy="12.5" r="2.1" fill="var(--accent)" />

    <!-- 解构「密」字笔画：宀（横·点·钩）+ 山（三竖）+ 心（弧） -->
    <g
      stroke="url(#seal-grad)"
      stroke-width="2.4"
      stroke-linecap="round"
      stroke-linejoin="round"
      fill="none"
    >
      <!-- 宀 · 横 -->
      <line x1="20.5" y1="24.5" x2="43.5" y2="24.5" />
      <!-- 宀 · 点 -->
      <line x1="24.5" y1="19" x2="24.5" y2="22" />
      <!-- 宀 · 钩 -->
      <path d="M43.5 24.5 a7.2 7.2 0 0 1 -5.6 6.2" />
      <!-- 山 · 三竖 -->
      <line x1="27" y1="35.5" x2="27" y2="43" />
      <line x1="32" y1="35.5" x2="32" y2="45.5" />
      <line x1="37" y1="35.5" x2="37" y2="43" />
      <!-- 心 · 底弧 -->
      <path d="M27.5 45 q4.5 4.5 9 0" />
    </g>

    <!-- 左下加密点阵（轻量密钥隐喻） -->
    <circle cx="13.5" cy="46.5" r="1.5" fill="var(--accent)" fill-opacity="0.6" />
    <circle cx="13.5" cy="51.5" r="1.5" fill="var(--accent)" fill-opacity="0.6" />
    <circle cx="18" cy="51.5" r="1.5" fill="var(--accent)" fill-opacity="0.6" />
  </svg>

  <!-- 文字块：「密语」渐变 + CIPHER 宽字距副标 -->
  {#if showWord}
    <div class="word">
      <span class="cn">密语</span>
      {#if showEn}
        <span class="dot" aria-hidden="true"></span>
        <span class="en">CIPHER</span>
      {/if}
    </div>
  {/if}
</div>

<style>
  .logo-word {
    display: inline-flex;
    align-items: center;
    gap: calc(var(--logo-size) * 0.32);
    user-select: none;
  }
  .seal {
    flex-shrink: 0;
    filter: drop-shadow(0 2px 8px color-mix(in srgb, var(--accent) 30%, transparent));
  }
  .word {
    display: inline-flex;
    align-items: baseline;
    gap: calc(var(--logo-size) * 0.28);
    min-width: 0;
  }
  .cn {
    font-family: var(--font-seal);
    font-size: calc(var(--logo-size) * 0.62);
    font-weight: 400;
    letter-spacing: 0.18em;
    text-indent: 0.18em;
    line-height: 1;
    background: linear-gradient(120deg, var(--text) 30%, var(--accent) 130%);
    -webkit-background-clip: text;
    background-clip: text;
    color: transparent;
    white-space: nowrap;
  }
  .dot {
    width: calc(var(--logo-size) * 0.09);
    height: calc(var(--logo-size) * 0.09);
    border-radius: 50%;
    background: var(--accent);
    opacity: 0.7;
    align-self: center;
    flex-shrink: 0;
  }
  .en {
    font-family: inherit;
    font-size: calc(var(--logo-size) * 0.26);
    font-weight: 300;
    letter-spacing: 0.22em;
    background: linear-gradient(120deg, var(--text-secondary) 30%, var(--accent) 140%);
    -webkit-background-clip: text;
    background-clip: text;
    color: transparent;
    white-space: nowrap;
  }
</style>
