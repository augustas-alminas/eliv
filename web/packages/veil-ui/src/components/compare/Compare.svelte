<script lang="ts">
  import { Kbd } from '../kbd';
  import type { Snippet } from 'svelte';
  import './compare.css';

  let {
    value = $bindable<'A' | 'B' | 'tie' | null>(null),
    label,
    tie = false,
    a,
    b,
  }: {
    /** The selected pane, a tie, or none yet. */
    value?: 'A' | 'B' | 'tie' | null;
    /** Offer "No difference" as an option. */
    tie?: boolean;
    /** Accessible name for the radio group: "Preferred output". */
    label: string;
    a: Snippet;
    b: Snippet;
  } = $props();

  const onkeydown = (event: KeyboardEvent): void => {
    if (event.key === 'ArrowRight' || event.key === 'ArrowLeft') {
      event.preventDefault();
      const order = tie ? (['A', 'B', 'tie'] as const) : (['A', 'B'] as const);
      const at = order.findIndex((side) => side === value);
      const step = event.key === 'ArrowRight' ? 1 : -1;
      value = order.at((at + step + order.length) % order.length) ?? 'A';
    }
  };
</script>

<div class="vl-compare" role="radiogroup" aria-label={label} tabindex="-1" {onkeydown}>
  {#each [['A', a], ['B', b]] as const as [side, pane] (side)}
    <div
      class="vl-compare-pane"
      role="radio"
      aria-checked={value === side}
      aria-label={`Option ${side}`}
      tabindex={value === side || (value === null && side === 'A') ? 0 : -1}
      onclick={() => (value = side)}
      onkeydown={(event) => {
        if (event.key === ' ' || event.key === 'Enter') {
          event.preventDefault();
          value = side;
        }
      }}
    >
      <div class="vl-compare-label">
        <span>{side}{#if value === side}{' '}<span class="vl-compare-chosen">· Chosen</span>{/if}</span>
        <Kbd keys={[side === 'A' ? '1' : '2']} />
      </div>
      {@render pane()}
    </div>
  {/each}
  {#if tie}
    <div
      class="vl-compare-tie"
      role="radio"
      aria-checked={value === 'tie'}
      tabindex={value === 'tie' ? 0 : -1}
      onclick={() => (value = 'tie')}
      onkeydown={(event) => {
        if (event.key === ' ' || event.key === 'Enter') {
          event.preventDefault();
          value = 'tie';
        }
      }}
    >
      No difference{#if value === 'tie'}{' '}<span class="vl-compare-chosen">· Chosen</span>{/if}
    </div>
  {/if}
</div>
