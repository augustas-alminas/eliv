<script module lang="ts">
  export type { MenuEntry } from './entry';
</script>

<script lang="ts">
  import { Icon, type IconName } from '../icon';
  import type { MenuEntry } from './entry';
  import { MenuControl } from './menu-control.svelte';
  import './menu.css';

  let {
    label,
    icon = 'more',
    words = false,
    entries,
  }: {
    /** What the menu holds: "More actions for this session". */
    label: string;
    icon?: IconName;
    /** Show the label beside the icon. */
    words?: boolean;
    entries: readonly MenuEntry[];
  } = $props();

  const id = $props.id();
  const menu = new MenuControl();
</script>

<button
  class="vl-menu-trigger"
  type="button"
  popovertarget={id}
  aria-haspopup="menu"
  aria-expanded={menu.open}
  aria-label={words ? undefined : label}
  bind:this={menu.trigger}
>
  <Icon name={icon} />{#if words}{label}{/if}
</button>
<div class="vl-menu" {id} popover="auto" role="menu" tabindex="-1" aria-label={label} bind:this={menu.surface} ontoggle={menu.ontoggle} onkeydown={menu.onkeydown}>
  {#each entries as entry, index (index)}
    {#if entry === 'separator'}
      <div class="vl-menu-sep" role="separator"></div>
    {:else}
      <button
        class="vl-menu-item"
        type="button"
        role={entry.checked === undefined ? 'menuitem' : 'menuitemcheckbox'}
        aria-checked={entry.checked}
        data-danger={entry.danger === true ? '' : undefined}
        disabled={entry.disabled === true}
        aria-keyshortcuts={entry.keys}
        onclick={() => {
          menu.close();
          entry.act();
        }}
      >
        {#if entry.checked !== undefined}<span class="vl-menu-tick">{#if entry.checked}<Icon name="check" />{/if}</span>
        {:else if entry.icon !== undefined}<Icon name={entry.icon} />{/if}
        <span class="vl-menu-label">{entry.label}</span>
        {#if entry.shortcut !== undefined}<span class="vl-menu-key" aria-hidden="true">{entry.shortcut}</span>{/if}
      </button>
    {/if}
  {/each}
</div>
