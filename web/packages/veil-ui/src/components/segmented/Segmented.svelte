<script module lang="ts">
  import type { IconName } from '../icon';

  export interface Segment {
    readonly value: string;
    readonly label: string;
    readonly icon?: IconName;
    /** Show only the icon; the label stays as the accessible name. */
    readonly iconOnly?: true;
  }
</script>

<script lang="ts">
  import { Icon } from '../icon';
  import './segmented.css';

  let {
    value = $bindable(''),
    segments,
    label,
    size = 'md',
    full = false,
    onchange,
  }: {
    value?: string;
    segments: readonly Segment[];
    /** What the choice is about ("Theme", "Diff view"). */
    label: string;
    size?: 'md' | 'sm';
    /** Stretch segments equally across the available width. */
    full?: boolean;
    onchange?: (value: string) => void;
  } = $props();

  const name = $props.id();
</script>

<div
  class="vl-segmented"
  data-size={size === 'sm' ? 'sm' : undefined}
  data-full={full ? '' : undefined}
  role="radiogroup"
  aria-label={label}
>
  {#each segments as segment (segment.value)}
    <label class="vl-segment">
      <input
        class="vl-segment-input"
        type="radio"
        {name}
        value={segment.value}
        bind:group={value}
        aria-label={segment.iconOnly === true ? segment.label : undefined}
        onchange={() => onchange?.(value)}
      />
      <span class="vl-segment-face">
        {#if segment.icon !== undefined}<Icon name={segment.icon} />{/if}
        {#if segment.iconOnly !== true}{segment.label}{/if}
      </span>
    </label>
  {/each}
</div>
