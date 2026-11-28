<script lang="ts">
  import { Icon } from '../icon';
  import { Kbd } from '../kbd';
  import { PaletteControl, type PaletteCommand } from './palette.svelte';
  import './command-palette.css';

  let {
    commands,
    open = $bindable(false),
    label = 'Commands',
    placeholder = 'Search commands',
    shortcut = true,
  }: {
    commands: readonly PaletteCommand[];
    open?: boolean;
    /** What the palette searches, for a screen reader. */
    label?: string;
    placeholder?: string;
    /** Ctrl K and ⌘ K open and close it from anywhere in the app. One palette per app binds them. */
    shortcut?: boolean;
  } = $props();

  const id = $props.id();
  const palette = new PaletteControl(() => commands);

  $effect(() => {
    const dialog = palette.dialog;
    if (dialog === undefined) return;
    if (open && !dialog.open) {
      palette.search('');
      dialog.showModal();
    } else if (!open && dialog.open) dialog.close();
  });
</script>

<svelte:window
  onkeydown={(event) => {
    if (!shortcut || !PaletteControl.isShortcut(event)) return;
    // Another modal dialog holds the window: the palette never opens over it, where its acts could pull the page away.
    if ([...document.querySelectorAll('dialog:modal')].some((dialog) => dialog !== palette.dialog)) return;
    event.preventDefault();
    open = !open;
  }}
/>

<dialog class="vl-palette" aria-label={label} bind:this={palette.dialog} onclose={() => (open = false)}>
  <div class="vl-palette-head">
    <Icon name="search" />
    <input
      class="vl-palette-input"
      type="text"
      role="combobox"
      aria-label={label}
      aria-expanded="true"
      aria-controls={`${id}-list`}
      aria-autocomplete="list"
      aria-activedescendant={palette.current === undefined ? undefined : `${id}-${palette.active}`}
      autocomplete="off"
      spellcheck="false"
      {placeholder}
      value={palette.query}
      oninput={(event) => palette.search(event.currentTarget.value)}
      onkeydown={palette.onkeydown}
    />
  </div>
  {#if palette.matches.length > 0}
    <div class="vl-palette-list" id={`${id}-list`} role="listbox" aria-label={label} bind:this={palette.list}>
      {#each palette.groups as group, at (group.label ?? '')}
        <div class="vl-palette-group" role="group" aria-labelledby={group.label === undefined ? undefined : `${id}-group-${at}`}>
          {#if group.label !== undefined}<div class="vl-palette-heading" id={`${id}-group-${at}`}>{group.label}</div>{/if}
          {#each group.entries as { command, index } (command.id)}
            <button
              class="vl-palette-option"
              id={`${id}-${index}`}
              type="button"
              role="option"
              tabindex="-1"
              aria-selected={index === palette.active}
              onpointermove={() => (palette.active = index)}
              onclick={() => palette.run(command)}
            >
              {#if command.icon !== undefined}<Icon name={command.icon} />{/if}
              <span class="vl-palette-label">{command.label}</span>
              {#if command.keys !== undefined}<Kbd keys={command.keys} />{/if}
            </button>
          {/each}
        </div>
      {/each}
    </div>
  {:else}
    <p class="vl-palette-empty" id={`${id}-list`}>{palette.summary}</p>
  {/if}
  <div class="vl-palette-foot" aria-hidden="true">
    <span><Kbd keys={['↑', '↓']} /> to move</span>
    <span><Kbd keys={['Enter']} /> to run</span>
    <span><Kbd keys={['Esc']} /> to close</span>
  </div>
  <span class="vl-palette-count" role="status">{palette.summary}</span>
</dialog>
