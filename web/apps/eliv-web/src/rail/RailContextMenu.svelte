<script lang="ts">
  import { Icon } from 'veil-ui';
  import type { RailContextControl } from './context-control.svelte';

  let { ctx }: { ctx: RailContextControl } = $props();
</script>

<svelte:window
  onkeydown={(event) => {
    if (ctx.active !== null && event.key === 'Escape') ctx.close();
  }}
/>

{#if ctx.active !== null}
  <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
  <div
    class="eliv-rail-ctx-backdrop"
    onclick={() => ctx.close()}
    oncontextmenu={(event) => {
      event.preventDefault();
      ctx.close();
    }}
  ></div>
  <div class="eliv-rail-ctx" role="menu" style:left={`${String(ctx.active.x)}px`} style:top={`${String(ctx.active.y)}px`}>
    {#each ctx.active.entries as entry, idx (idx)}
      {#if entry === 'separator'}
        <div class="eliv-rail-ctx-sep" role="separator"></div>
      {:else}
        <button
          class="eliv-rail-ctx-item"
          type="button"
          role="menuitem"
          data-danger={entry.danger === true ? '' : undefined}
          disabled={entry.disabled === true}
          onclick={() => {
            ctx.close();
            entry.act();
          }}
        >
          {#if entry.icon !== undefined}<Icon name={entry.icon} />{/if}
          <span>{entry.label}</span>
        </button>
      {/if}
    {/each}
  </div>
{/if}
