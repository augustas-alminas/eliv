<script lang="ts">
  import { untrack } from 'svelte';
  import { useWorkbench, type HarnessKind } from '$core';
  import { TerminalControl } from './terminal-control.svelte';

  let {
    sessionId,
    active,
    harness,
    linkSessionId,
  }: {
    sessionId: string;
    active: boolean;
    harness?: HarnessKind;
    linkSessionId?: string;
  } = $props();

  const store = useWorkbench();
  const control = new TerminalControl();
  let host = $state<HTMLElement>();
  const stableId = $derived(sessionId);

  $effect(() => {
    const el = host;
    const id = stableId;
    if (el === undefined) return;
    const { prefs, resolvedHarness, previewOwner } = untrack(() => ({
      prefs: store.termPrefs.value,
      resolvedHarness: harness ?? store.sessions.find((s) => s.id === id)?.harness ?? 'shell',
      previewOwner: linkSessionId ?? id,
    }));
    return control.mount(el, store.api, id, prefs, resolvedHarness, (target) => {
      if (target.kind === 'file') {
        store.openPreviewFile(target.path, {
          line: target.line,
          sessionId: previewOwner,
          source: 'terminal_link',
        });
      }
    });
  });

  $effect(() => {
    control.applyPrefs(store.termPrefs.value);
  });

  $effect(() => {
    control.setActive(active);
  });

  $effect(() => {
    control.setResizing(store.resizing);
  });
</script>

<div class="eliv-term-slot" data-active={active ? '' : undefined} inert={!active}>
  <div class="eliv-term-host" bind:this={host}></div>
</div>
