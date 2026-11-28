<script lang="ts">
  import './icon.css';
  import { GLYPHS, type IconName } from './glyphs';

  let {
    name,
    size = 'md',
    label,
  }: {
    name: IconName;
    /** md sits beside body text, lg in an identity or an empty state's lead, xl alone in an empty state. */
    size?: 'md' | 'lg' | 'xl';
    /** An icon beside a word is decorative and silent. One standing alone is named. */
    label?: string;
  } = $props();
</script>

<svg
  class="vl-icon"
  data-size={size}
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width="1.6"
  stroke-linecap="square"
  stroke-linejoin="miter"
  role={label === undefined ? undefined : 'img'}
  aria-label={label}
  aria-hidden={label === undefined ? 'true' : undefined}
  focusable="false"
>
  {#each GLYPHS[name] as shape, index (index)}
    {#if 'path' in shape}
      <path d={shape.path} stroke-width={'heavy' in shape ? '3.2' : undefined} />
    {:else if 'circle' in shape}
      <circle cx={shape.circle[0]} cy={shape.circle[1]} r={shape.circle[2]} />
    {:else if 'rect' in shape}
      <rect x={shape.rect[0]} y={shape.rect[1]} width={shape.rect[2]} height={shape.rect[3]} rx={shape.rect[4]} />
    {:else}
      <ellipse cx={shape.ellipse[0]} cy={shape.ellipse[1]} rx={shape.ellipse[2]} ry={shape.ellipse[3]} />
    {/if}
  {/each}
</svg>
