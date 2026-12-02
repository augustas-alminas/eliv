<script lang="ts">
  import { Icon, useHoverCard, useToaster } from 'veil-ui';
  import {
    railQuickActionsFor,
    runSessionReopen,
    runSessionResume,
    runSessionSettle,
    useWorkbench,
    type SessionView,
  } from '$core';

  let {
    session,
    menuOpen = false,
    onOpenMenu,
  }: {
    session: SessionView;
    menuOpen?: boolean;
    onOpenMenu: (anchor: HTMLElement) => void;
  } = $props();

  const store = useWorkbench();
  const hover = useHoverCard();
  const toaster = useToaster();

  const parent = $derived(
    session.parent_session_id === null ? undefined : store.sessionById.get(session.parent_session_id),
  );
  const quick = $derived(railQuickActionsFor(session, parent));

  function keepKeyInside(event: KeyboardEvent): void {
    if (event.key === 'Enter' || event.key === ' ') event.stopPropagation();
  }

  function run(event: MouseEvent, fn: () => void): void {
    event.stopPropagation();
    hover.close();
    fn();
  }
</script>

<div class="eliv-card-acts">
  {#if quick.resume}
    <button
      class="eliv-card-act"
      type="button"
      aria-label={`Resume ${session.title} in terminal`}
      title="Resume in terminal"
      onclick={(event) => run(event, () => runSessionResume(store, session.id, toaster))}
      onkeydown={keepKeyInside}
    >
      <Icon name="play" />
    </button>
  {/if}

  {#if quick.settle === 'settle'}
    <button
      class="eliv-card-act"
      type="button"
      aria-label={`Settle ${session.title}`}
      title="Settle session"
      onclick={(event) => run(event, () => runSessionSettle(store, session, toaster))}
      onkeydown={keepKeyInside}
    >
      <Icon name="check" />
    </button>
  {:else if quick.settle === 'reopen'}
    <button
      class="eliv-card-act"
      type="button"
      aria-label={`Reopen ${session.title}`}
      title="Reopen session"
      onclick={(event) => run(event, () => runSessionReopen(store, session.id, toaster))}
      onkeydown={keepKeyInside}
    >
      <Icon name="refresh" />
    </button>
  {/if}

  <button
    class="eliv-card-act"
    type="button"
    aria-label={`More actions for ${session.title}`}
    aria-haspopup="menu"
    aria-expanded={menuOpen}
    data-active={menuOpen ? '' : undefined}
    title="More actions"
    onclick={(event) => {
      const anchor = event.currentTarget;
      run(event, () => onOpenMenu(anchor));
    }}
    onkeydown={keepKeyInside}
  >
    <Icon name="more" />
  </button>
</div>
