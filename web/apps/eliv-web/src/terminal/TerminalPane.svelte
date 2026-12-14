<script lang="ts">
  import { untrack, type Snippet } from 'svelte';
  import { Icon, Menu, Segmented, useToaster, type Segment } from 'veil-ui';
  import {
    buildSessionOverflowEntries,
    HarnessMark,
    isRunningSession,
    selectMountedTerminals,
    SessionStatusBadge,
    settleActionFor,
    touchRecent,
    useWorkbench,
  } from '$core';
  import { TerminalHeaderControl } from './header-control.svelte';
  import TerminalInstance from './TerminalInstance.svelte';
  import ReplyImages from './ReplyImages.svelte';
  import './terminal-pane.css';

  let { visible, transcript }: { visible: boolean; transcript: Snippet } = $props();

  const store = useWorkbench();
  const toaster = useToaster();
  const header = new TerminalHeaderControl();

  /** Browser terminals kept mounted in this tab; older ones replay the daemon's buffer when reopened. */
  const MAX_MOUNTED_TERMINALS = 8;
  /** Bounds the remembered history; dead sessions in it never take a mounted slot. */
  const MAX_RECENT_HISTORY = MAX_MOUNTED_TERMINALS * 4;

  const modeSegments: readonly Segment[] = [
    { value: 'terminal', label: 'Terminal' },
    { value: 'transcript', label: 'Transcript' },
  ];

  const session = $derived(store.selectedSession);
  const project = $derived(session === undefined ? undefined : store.projectById.get(session.project_id));
  const parent = $derived(
    session === undefined || session.parent_session_id === null
      ? undefined
      : store.sessionById.get(session.parent_session_id),
  );
  const queuedMessages = $derived(session?.delegation?.queued_messages ?? 0);
  const showingTranscript = $derived(session !== undefined && (!session.pty_alive || store.sessionMode === 'transcript'));
  const settleAction = $derived(session === undefined ? null : settleActionFor(session, parent));
  const settleArmed = $derived(session !== undefined && header.isSettleArmed(session.id));
  const overflowEntries = $derived(
    session === undefined
      ? []
      : buildSessionOverflowEntries(store, session, toaster, () => header.beginEdit(session)),
  );

  // A session gets a browser terminal (xterm.js + WebSocket) only once it is shown as one.
  let recentTerminalIds = $state<readonly string[]>([]);
  const activeTerminalId = $derived(visible && session !== undefined && !showingTranscript ? session.id : null);
  const mountedTerminalIds = $derived(
    selectMountedTerminals(store.liveSessionIds, recentTerminalIds, activeTerminalId, MAX_MOUNTED_TERMINALS),
  );

  $effect(() => {
    const id = activeTerminalId;
    if (id === null) return;
    untrack(() => {
      if (recentTerminalIds[0] !== id) {
        recentTerminalIds = touchRecent(recentTerminalIds, id).slice(0, MAX_RECENT_HISTORY);
      }
    });
  });

  $effect(() => {
    const selectedId = session?.id;
    if (selectedId !== header.armedSettleSessionId) header.disarm();
  });

  $effect(() => () => header.dispose());

  function focusTitle(node: HTMLInputElement): void {
    node.focus();
    node.select();
  }

  function onTitleKey(event: KeyboardEvent): void {
    if (session === undefined) return;
    if (event.key === 'Enter') void header.commit(store, session, toaster);
    else if (event.key === 'Escape') header.cancel();
  }
</script>

<main class="eliv-term" aria-label="Session view" data-hidden={visible ? undefined : ''} inert={!visible}>
  <header class="eliv-term-head">
    <div class="eliv-term-meta">
      {#if session !== undefined}
        {#if project !== undefined}
          <span class="eliv-term-crumb">{project.name}</span>
          <span class="eliv-term-sep eliv-term-crumb-sep" aria-hidden="true">/</span>
        {/if}
        {#if parent !== undefined}
          <button class="eliv-term-parent" type="button" title={parent.title} onclick={() => store.selectSession(parent.id)}>
            ← {parent.title}
          </button>
          <span class="eliv-term-sep" aria-hidden="true">/</span>
        {/if}
        <span class="eliv-term-mark" role="img" aria-label={session.profile_name} title={session.profile_name}>
          <HarnessMark harness={session.harness} size="sm" badge={store.profileBadges.get(session.profile_name)} />
        </span>
        {#if header.editing}
          <input
            class="eliv-term-title-input"
            bind:value={header.draft}
            aria-label="Session title"
            {@attach focusTitle}
            onblur={() => void header.commit(store, session, toaster)}
            onkeydown={onTitleKey}
          />
        {:else}
          <button
            class="eliv-term-title"
            type="button"
            title="Click to rename"
            onclick={() => header.beginEdit(session)}
          >
            {session.title}
          </button>
        {/if}
        <SessionStatusBadge {session} hideReady />
        {#if (session.active_subagents ?? 0) > 0}
          {@const subCount = session.active_subagents ?? 0}
          <span class="eliv-term-subagents" title="Active harness subagents running in this session"
            >{subCount} {subCount === 1 ? 'subagent' : 'subagents'}</span
          >
        {/if}
        {#if queuedMessages > 0}
          <span class="eliv-term-queued" title="Parent messages waiting for this run's current step to finish"
            >{queuedMessages} queued</span
          >
        {/if}
      {/if}
    </div>

    {#if session !== undefined}
      <div class="eliv-term-acts">
        {#if session.pty_alive}
          <Segmented
            label="Session display mode"
            value={store.sessionMode}
            segments={modeSegments}
            onchange={(val) => store.setSessionMode(val === 'transcript' ? 'transcript' : 'terminal')}
          />
          <span class="eliv-term-divider" aria-hidden="true"></span>
        {/if}

        {#if settleAction === 'settle'}
          <button
            type="button"
            class="eliv-term-act"
            data-armed={settleArmed ? '' : undefined}
            aria-label={settleArmed ? 'Confirm settling running session' : 'Settle session'}
            title={settleArmed
              ? 'Click again to stop the running terminal and settle'
              : isRunningSession(session)
                ? 'Settle session (click twice while running)'
                : 'Settle session'}
            onclick={() => header.requestSettle(store, session, toaster)}
            onblur={() => header.disarm()}
            onkeydown={(event) => {
              if (event.key === 'Escape' && settleArmed) {
                event.preventDefault();
                header.disarm();
              }
            }}
          >
            <Icon name="check" />
            <span class="eliv-term-act-label">{settleArmed ? 'Settle running?' : 'Settle'}</span>
          </button>
        {:else if settleAction === 'reopen'}
          <button
            type="button"
            class="eliv-term-act"
            aria-label="Reopen session"
            title="Reopen session"
            onclick={() => header.reopen(store, session.id, toaster)}
          >
            <Icon name="refresh" />
            <span class="eliv-term-act-label">Reopen</span>
          </button>
        {/if}

        <Menu label={`More actions for ${session.title}`} entries={overflowEntries} />
      </div>
    {/if}
  </header>

  <div class="eliv-term-stage" data-centered={store.workbenchLayout.centerSoloTerminal ? '' : undefined}>
    {#each mountedTerminalIds as liveId (liveId)}
      <TerminalInstance sessionId={liveId} active={activeTerminalId === liveId} />
    {/each}

    {#if visible && showingTranscript}
      <div class="eliv-term-transcript">
        {@render transcript()}
      </div>
    {/if}
  </div>

  {#if session !== undefined && activeTerminalId === session.id && session.harness !== 'shell'}
    {#key session.id}
      <ReplyImages {session} />
    {/key}
  {/if}
</main>
