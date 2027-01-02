<script lang="ts" module>
  // 模块级自增序号：多实例同页时渐变 id 唯一，避免 url(#seal-grad) 跨实例错引
  let sealSeq = 0;
</script>

<script lang="ts">
  import sealMi from "$lib/brand/seal-mi.json";

  const uid = ++sealSeq;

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
  <!-- 图标：密码转盘环 + 小篆「密」字形（開元小篆 U+3EA75，见 src/lib/brand/seal-mi.json） -->
  <svg
    class="seal"
    width={size}
    height={size}
    viewBox="0 0 64 64"
    fill="none"
    xmlns="http://www.w3.org/2000/svg"
  >
    <defs>
      <linearGradient id={`seal-grad-u${uid}`} x1="8" y1="8" x2="56" y2="56" gradientUnits="userSpaceOnUse">
        <stop offset="0" stop-color="var(--accent)" />
        <stop offset="0.55" stop-color="var(--accent-hover)" />
        <stop offset="1" stop-color="var(--seal-deep, #0f766e)" />
      </linearGradient>
    </defs>

    <!-- 密码转盘环：细圆环 + 缺口（保险柜转盘隐喻），缺口朝右上 -->
    <circle
      cx="32"
      cy="32"
      r="27.5"
      stroke={`url(#seal-grad-u${uid})`}
      stroke-width="2"
      stroke-linecap="round"
      stroke-dasharray="150 22.8"
      transform="rotate(-55 32 32)"
      opacity="0.9"
    />

    <!-- 缺口刻度点（转盘指针） -->
    <circle cx="52.5" cy="12.5" r="2.1" fill="var(--accent)" />

    <!-- 小篆「密」：渐变填充（随主题；透明底上禁纯白） -->
    <path d={sealMi.d} fill={`url(#seal-grad-u${uid})`} />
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
