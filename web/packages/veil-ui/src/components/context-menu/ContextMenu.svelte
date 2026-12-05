<script lang="ts">
  import { Icon } from '../icon';
  import type { ContextMenuControl } from './context-menu-control.svelte';
  import './context-menu.css';

  let { control }: { control: ContextMenuControl } = $props();
</script>

<div
  class="vl-ctx-menu"
  popover="auto"
  role="menu"
  tabindex="-1"
  aria-label={control.label}
  bind:this={control.surface}
  ontoggle={control.ontoggle}
  onkeydown={control.onkeydown}
>
  {#each control.entries as entry, index (index)}
    {#if entry === 'separator'}
      <div class="vl-ctx-sep" role="separator"></div>
    {:else}
      <button
        class="vl-ctx-item"
        type="button"
        role={entry.checked === undefined ? 'menuitem' : 'menuitemcheckbox'}
        aria-checked={entry.checked}
        data-danger={entry.danger === true ? '' : undefined}
        disabled={entry.disabled === true}
        aria-keyshortcuts={entry.keys}
        onclick={() => {
          control.close();
          entry.act();
        }}
      >
        {#if entry.checked !== undefined}
          <span class="vl-ctx-tick">{#if entry.checked}<Icon name="check" />{/if}</span>
        {:else if entry.icon !== undefined}
          <Icon name={entry.icon} />
        {/if}
        <span class="vl-ctx-label">{entry.label}</span>
        {#if entry.shortcut !== undefined}
          <span class="vl-ctx-key" aria-hidden="true">{entry.shortcut}</span>
        {/if}
      </button>
    {/if}
  {/each}
</div>
