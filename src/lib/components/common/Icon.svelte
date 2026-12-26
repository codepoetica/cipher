<script lang="ts">
  import { ICONS } from "./icon-paths";

  let { name, size = 16, strokeWidth = 2 }: { name: string; size?: number; strokeWidth?: number } = $props();
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width={strokeWidth}
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
>
  {@html ICONS[name] ?? ""}
</svg>
