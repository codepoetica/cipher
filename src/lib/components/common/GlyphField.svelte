<script lang="ts" module>
  // mulberry32:种子确定性 PRNG(横幅"确定性伪随机可复现"同款语义),无 Math.random
  function mulberry32(a: number) {
    return function () {
      a |= 0;
      a = (a + 0x6d2b79f5) | 0;
      let t = Math.imul(a ^ (a >>> 15), 1 | a);
      t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
  }
</script>

<script lang="ts">
  import field from "$lib/brand/glyph-field.json";

  let {
    seed = 7,
    density = 0.5,
  }: {
    /** 布局种子:同 seed 同布局(可复现) */
    seed?: number;
    /** 密度 0-1:0 渲染空场;>0 时实例数下限 8 */
    density?: number;
  } = $props();

  // 字形布局:位置随机、中心留白(横幅"四周密中心疏"语言)、尺寸 24-96、旋转 ±15°、透明度三档
  // 全部在派生上下文内计算(种子 PRNG 每次重算重建,props 变更即重布局且保持确定性)
  type Instance = { d: string; x: number; y: number; size: number; rotate: number; tier: number };
  const instances: Instance[] = $derived.by(() => {
    const rand = mulberry32(seed);
    const count = density <= 0 ? 0 : Math.max(8, Math.round(26 * density));
    const CENTER = { x0: 260, x1: 540, y0: 140, y1: 360 };
    const TIERS = [0.5, 0.75, 1];
    const list: Instance[] = [];
    let guard = 0;
    while (list.length < count && guard < count * 20) {
      guard += 1;
      const x = 10 + rand() * 760;
      const y = 10 + rand() * 460;
      // 中心留白:原点落入中心矩形则重抽(最多 20×count 次后放行,防死循环)
      if (x > CENTER.x0 && x < CENTER.x1 && y > CENTER.y0 && y < CENTER.y1 && guard <= count * 10) continue;
      const glyph = field.chars[Math.floor(rand() * field.chars.length)];
      list.push({
        d: glyph.d,
        x: +x.toFixed(1),
        y: +y.toFixed(1),
        size: Math.round(24 + rand() * 72),
        rotate: +((rand() - 0.5) * 30).toFixed(1),
        tier: TIERS[Math.floor(rand() * TIERS.length)],
      });
    }
    return list;
  });
</script>

<!-- 字形场纹理:纯静态 SVG,currentColor 随主题;宿主负责 position:relative + overflow:hidden -->
<svg
  class="glyph-field"
  viewBox="0 0 800 500"
  preserveAspectRatio="xMidYMid slice"
  aria-hidden="true"
  style:opacity="var(--glyphfield-opacity)"
>
  {#each instances as inst}
    <g
      class="gf-char"
      data-x={inst.x}
      data-y={inst.y}
      transform={`translate(${inst.x} ${inst.y}) rotate(${inst.rotate}) scale(${inst.size / 100})`}
    >
      <path d={inst.d} fill="currentColor" opacity={inst.tier} />
    </g>
  {/each}
</svg>

<style>
  .glyph-field {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    pointer-events: none;
    /* 显式置底:宿主的 "> * 抬层" 规则不依赖 DOM 顺序即正确分层 */
    z-index: 0;
  }
</style>
