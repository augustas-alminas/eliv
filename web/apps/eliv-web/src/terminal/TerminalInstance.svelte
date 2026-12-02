<script lang="ts">
  import { untrack } from 'svelte';
  import { useWorkbench, type HarnessKind, type TerminalRenderer } from '$core';
  import { TerminalControl } from './terminal-control.svelte';

  let {
    sessionId,
    active,
    harness,
    linkSessionId,
    renderer,
  }: {
    sessionId: string;
    active: boolean;
    harness?: HarnessKind;
    linkSessionId?: string;
    /** Optional renderer override (e.g. `'dom'` inside ephemeral dialogs to avoid extra WebGL contexts). */
    renderer?: TerminalRenderer;
  } = $props();

  const store = useWorkbench();
  const control = new TerminalControl();
  let host = $state<HTMLElement>();
  const stableId = $derived(sessionId);
  const effectivePrefs = $derived(
    renderer === undefined ? store.termPrefs.value : { ...store.termPrefs.value, renderer },
  );

  $effect(() => {
    const el = host;
    const id = stableId;
    if (el === undefined) return;
    const { prefs, resolvedHarness, previewOwner } = untrack(() => ({
      prefs: effectivePrefs,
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
    control.applyPrefs(effectivePrefs);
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
