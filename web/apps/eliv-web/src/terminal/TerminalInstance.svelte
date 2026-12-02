<script lang="ts">
  import { untrack } from 'svelte';
  import { SlotPresence, useWorkbench, type HarnessKind, type TerminalRenderer } from '$core';
  import { TerminalControl } from './terminal-control.svelte';

  let {
    sessionId,
    active,
    harness,
    linkSessionId,
    renderer,
    ephemeral = false,
  }: {
    sessionId: string;
    active: boolean;
    harness?: HarnessKind;
    linkSessionId?: string;
    /** Optional renderer override (e.g. `'dom'` inside ephemeral dialogs to avoid extra WebGL contexts). */
    renderer?: TerminalRenderer;
    /** Ephemeral modal terminal: skips auto-focus, bubbles Escape/Tab to `<dialog>`, and disables file preview links. */
    ephemeral?: boolean;
  } = $props();

  const store = useWorkbench();
  const control = new TerminalControl();
  const presence = new SlotPresence();
  let host = $state<HTMLElement>();
  const stableId = $derived(sessionId);
  const effectivePrefs = $derived(
    renderer === undefined ? store.termPrefs.value : { ...store.termPrefs.value, renderer },
  );

  $effect(() => {
    const el = host;
    const id = stableId;
    if (el === undefined) return;
    const { prefs, resolvedHarness, previewOwner, isEphemeral } = untrack(() => ({
      prefs: effectivePrefs,
      resolvedHarness: harness ?? store.sessions.find((s) => s.id === id)?.harness ?? 'shell',
      previewOwner: linkSessionId ?? id,
      isEphemeral: ephemeral,
    }));
    const unmount = control.mount(
      el,
      store.api,
      id,
      prefs,
      resolvedHarness,
      isEphemeral
        ? undefined
        : (target) => {
            if (target.kind === 'file') {
              store.openPreviewFile(target.path, {
                line: target.line,
                sessionId: previewOwner,
                source: 'terminal_link',
              });
            }
          },
      isEphemeral,
    );
    const stopDraws = control.onRender(() => presence.markDrawn());
    return () => {
      stopDraws();
      unmount();
    };
  });

  $effect(() => {
    control.applyPrefs(effectivePrefs);
  });

  $effect(() => {
    const isActive = active;
    // Only `active` drives this; the presence reads its own state while it updates.
    untrack(() => {
      presence.setActive(isActive);
      control.setActive(isActive);
    });
  });

  $effect(() => {
    if (active && presence.shown && !ephemeral) control.focus();
  });

  $effect(() => {
    control.setResizing(store.resizing);
  });

  $effect(() => () => presence.dispose());
</script>

<div
  class="eliv-term-slot"
  data-active={active ? '' : undefined}
  data-placed={presence.placed ? '' : undefined}
  data-shown={presence.shown ? '' : undefined}
  inert={!active}
>
  <div class="eliv-term-host" bind:this={host}></div>
</div>
