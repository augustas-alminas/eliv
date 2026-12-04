<script lang="ts">
  let {
    filled = false,
    color = 'currentColor',
    size = 13,
  }: {
    filled?: boolean;
    color?: string;
    size?: number;
  } = $props();
</script>

<svg
  class="eliv-wf-flow-svg"
  width={size}
  height={size}
  viewBox="0 0 14 14"
  aria-hidden="true"
>
  <path
    d="M2.2 2.4 H8.1 L12.4 7 L8.1 11.6 H2.2 Z"
    fill={filled ? color : 'var(--vl-surface)'}
    stroke={color}
    stroke-width="1.7"
    stroke-linejoin="round"
  />
</svg>
