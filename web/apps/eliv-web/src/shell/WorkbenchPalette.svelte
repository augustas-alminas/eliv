<script lang="ts">
  import { CommandPalette, useToaster } from 'veil-ui';
  import { isPaletteChord, useWorkbench } from '$core';
  import { buildPaletteCommands } from './palette-commands';
  import RenameSessionDialog from './RenameSessionDialog.svelte';

  const store = useWorkbench();
  const toaster = useToaster();

  let open = $state(false);
  let renameId = $state<string | null>(null);
  let renameDraft = $state('');

  function openRename(sessionId: string): void {
    renameDraft = store.sessionById.get(sessionId)?.title ?? '';
    renameId = sessionId;
  }

  // Built only while open, so store updates cost nothing while the palette is closed.
  const commands = $derived(open ? buildPaletteCommands(store, toaster, openRename) : []);

  function onKey(event: KeyboardEvent): void {
    if (!isPaletteChord(event)) return;
    // Another modal dialog holds the window: the palette never opens over it.
    if (document.querySelector('dialog:modal:not(.vl-palette)') !== null) return;
    event.preventDefault();
    open = !open;
  }
</script>

<svelte:window onkeydown={onKey} />

<CommandPalette bind:open {commands} label="Commands" placeholder="Search sessions and commands" />
<RenameSessionDialog bind:sessionId={renameId} bind:draft={renameDraft} />
