<script lang="ts">
  import { estimateStrength } from "$lib/password-strength";

  let { value }: { value: string } = $props();

  const s = $derived(estimateStrength(value));
  const COLORS = ["var(--health-pwned)", "var(--warn)", "#eab308", "#22c55e", "#10b981"];
</script>

{#if value}
  <div class="strength">
    <div class="strength-bar">
      <div
        class="strength-fill"
        style:width={`${(s.score + 1) * 20}%`}
        style:background={COLORS[s.score]}
      ></div>
    </div>
    <span class="strength-label" style:color={COLORS[s.score]}>
      {s.label} · 暴力破解约需 {s.crackTime}
    </span>
  </div>
{/if}

<style>
  .strength {
    margin-top: 4px;
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .strength-bar {
    flex: 1;
    height: 5px;
    border-radius: 3px;
    background: var(--border);
    overflow: hidden;
  }
  .strength-fill {
    height: 100%;
    border-radius: 3px;
    transition: width 0.25s ease, background 0.25s ease;
  }
  .strength-label {
    font-size: 11px;
    white-space: nowrap;
  }
</style>
