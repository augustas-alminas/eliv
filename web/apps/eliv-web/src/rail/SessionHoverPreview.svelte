<script lang="ts">
  import { Icon, Status, Tag, useHoverCard, useToaster } from 'veil-ui';
  import {
    CompactedMark,
    delegationStatePresentation,
    primaryPullRequest,
    projectRelativePath,
    sessionStatusPresentation,
    sessionWorkLine,
    settleActionFor,
    useWorkbench,
    type SessionView,
  } from '$core';
  import {
    runSessionCancel,
    runSessionReopen,
    runSessionResume,
    runSessionSettle,
    runSessionStop,
  } from './rail-menu';
  import { compactAge, formatTimestamp } from './rail-time';
  import './session-hover.css';

  let {
    session,
    projectName,
    projectRoot = null,
    childrenRuns = [],
    nowMs = Date.now(),
    onRename,
  }: {
    session: SessionView;
    projectName: string;
    projectRoot?: string | null;
    childrenRuns?: readonly SessionView[];
    nowMs?: number;
    onRename?: (() => void) | undefined;
  } = $props();

  const store = useWorkbench();
  const hover = useHoverCard();
  const toaster = useToaster();

  const statusInfo = $derived(
    session.kind === 'delegated'
      ? delegationStatePresentation(session)
      : sessionStatusPresentation(session.status, session.pty_alive),
  );
  const parent = $derived(session.parent_session_id === null ? undefined : store.sessionById.get(session.parent_session_id));
  const settleAction = $derived(settleActionFor(session, parent));
  const isActiveDelegation = $derived(
    session.kind === 'delegated' && (session.delegation?.state === 'running' || session.delegation?.state === 'queued'),
  );
  const work = $derived(sessionWorkLine(session));
  const pr = $derived(primaryPullRequest(session));
  const hasDiff = $derived(work !== null && (work.insertions > 0 || work.deletions > 0));
  // '' is the project root, which the project row already names; null is a folder outside the project.
  const folder = $derived(projectRoot === null ? session.cwd : projectRelativePath(session.cwd, projectRoot));
  const lastActive = $derived(compactAge(session.last_activity_at, nowMs));
  const shortNativeId = $derived(
    session.native_session_id === null ? null : session.native_session_id.slice(0, 8),
  );
  const activeSubagents = $derived(session.active_subagents ?? 0);
  const previewChildren = $derived(childrenRuns.slice(0, 5));
  const extraChildren = $derived(Math.max(0, childrenRuns.length - previewChildren.length));

  function act(fn: () => void): void {
    hover.close();
    fn();
  }
</script>

<div class="eliv-shov">
  <header class="eliv-shov-head">
    <div class="eliv-shov-title">{session.title}</div>
    <div class="eliv-shov-badges">
      <Status tone={statusInfo.tone} live={statusInfo.live}>{statusInfo.label}</Status>
      <Tag face="mono">{session.profile_name}</Tag>
      <span class="eliv-shov-mode">{session.pty_alive ? 'Live PTY' : 'Transcript'}</span>
    </div>
  </header>

  <div class="eliv-shov-facts">
    <div class="eliv-shov-row">
      <span class="eliv-shov-icon"><Icon name="folder" /></span>
      <span class="eliv-shov-val">{projectName}</span>
    </div>

    {#if folder !== ''}
      <div class="eliv-shov-row">
        <span class="eliv-shov-icon"><Icon name="terminal" /></span>
        <span class="eliv-shov-mono" title={session.cwd}>{folder ?? session.cwd}</span>
      </div>
    {/if}

    {#if work !== null}
      <div class="eliv-shov-row">
        <span class="eliv-shov-icon"><Icon name="branch" /></span>
        <span class="eliv-shov-git">
          {#if work.label !== null}
            <span class="eliv-shov-mono">{work.label}</span>
          {/if}
          {#if work.extra > 0}
            <span class="eliv-shov-muted">+{work.extra}</span>
          {/if}
          {#if hasDiff}
            <span class="eliv-shov-diff">
              <span class="eliv-shov-ins">+{work.insertions}</span>
              <span class="eliv-shov-del">-{work.deletions}</span>
            </span>
          {/if}
        </span>
      </div>
    {/if}

    {#if pr !== null}
      <div class="eliv-shov-row">
        <span class="eliv-shov-icon"><Icon name={pr.state === 'draft' ? 'pr-draft' : 'pr'} /></span>
        <span class="eliv-shov-val">
          <span class="eliv-shov-mono">#{pr.number}</span>
          {pr.title}
          {#if pr.state === 'draft'}
            <span class="eliv-shov-muted">· draft</span>
          {:else if pr.checks !== 'none'}
            <span class="eliv-shov-muted">· checks {pr.checks}</span>
          {/if}
        </span>
      </div>
    {/if}

    <div class="eliv-shov-row">
      <span class="eliv-shov-icon"><Icon name="clock" /></span>
      <span class="eliv-shov-val">
        Last active {lastActive === 'now' ? 'just now' : `${lastActive} ago`}
        <span class="eliv-shov-sep" aria-hidden="true">·</span>
        Started {formatTimestamp(session.created_at)}
      </span>
    </div>

    {#if session.compacted_at !== undefined}
      <div class="eliv-shov-row">
        <span class="eliv-shov-icon"><CompactedMark /></span>
        <span class="eliv-shov-val">Compacted {formatTimestamp(session.compacted_at)}, not continued</span>
      </div>
    {/if}

    {#if shortNativeId !== null || activeSubagents > 0 || childrenRuns.length > 0}
      <div class="eliv-shov-row">
        <span class="eliv-shov-icon"><Icon name="cpu" /></span>
        <span class="eliv-shov-val">
          {#if shortNativeId !== null}
            <span class="eliv-shov-mono" title={session.native_session_id ?? ''}>{shortNativeId}</span>
          {/if}
          {#if activeSubagents > 0}
            {#if shortNativeId !== null}<span class="eliv-shov-sep" aria-hidden="true">·</span>{/if}
            <span>{activeSubagents} active {activeSubagents === 1 ? 'subagent' : 'subagents'}</span>
          {/if}
          {#if childrenRuns.length > 0}
            {#if shortNativeId !== null || activeSubagents > 0}<span class="eliv-shov-sep" aria-hidden="true">·</span>{/if}
            <span>{childrenRuns.length} {childrenRuns.length === 1 ? 'delegation' : 'delegations'}</span>
          {/if}
        </span>
      </div>
    {/if}
  </div>

  {#if previewChildren.length > 0}
    <div class="eliv-shov-children">
      {#each previewChildren as child (child.id)}
        {@const childInfo = delegationStatePresentation(child)}
        <div class="eliv-shov-child">
          <span class="eliv-shov-child-title">{child.title}</span>
          <span class="eliv-shov-child-meta">{child.profile_name} · {childInfo.label}</span>
        </div>
      {/each}
      {#if extraChildren > 0}
        <div class="eliv-shov-muted">+{extraChildren} more</div>
      {/if}
    </div>
  {/if}

  {#if session.error_message !== null && session.error_message !== ''}
    <div class="eliv-shov-error">{session.error_message}</div>
  {/if}

  <div class="eliv-shov-foot" role="toolbar" aria-label="Session actions">
    {#if isActiveDelegation}
      <button
        type="button"
        class="eliv-shov-act"
        data-tone="danger"
        title="Cancel delegation"
        onclick={() => act(() => runSessionCancel(store, session.id, toaster))}
      >
        <Icon name="stop" />
        <span>Cancel</span>
      </button>
    {:else if session.pty_alive}
      <button
        type="button"
        class="eliv-shov-act"
        title="Stop terminal"
        onclick={() => act(() => runSessionStop(store, session.id, toaster))}
      >
        <Icon name="stop" />
        <span>Stop</span>
      </button>
    {:else}
      <button
        type="button"
        class="eliv-shov-act"
        title="Resume in terminal"
        onclick={() => act(() => runSessionResume(store, session.id, toaster))}
      >
        <Icon name="play" />
        <span>Resume</span>
      </button>
    {/if}

    {#if settleAction === 'settle'}
      <button
        type="button"
        class="eliv-shov-act"
        title="Settle session"
        onclick={() => act(() => runSessionSettle(store, session.id, toaster))}
      >
        <Icon name="check" />
        <span>Settle</span>
      </button>
    {:else if settleAction === 'reopen'}
      <button
        type="button"
        class="eliv-shov-act"
        title="Reopen session"
        onclick={() => act(() => runSessionReopen(store, session.id, toaster))}
      >
        <Icon name="refresh" />
        <span>Reopen</span>
      </button>
    {/if}

    {#if onRename !== undefined}
      <button
        type="button"
        class="eliv-shov-act"
        title="Rename session"
        onclick={() => act(() => onRename())}
      >
        <Icon name="tag" />
        <span>Rename</span>
      </button>
    {/if}

    <button
      type="button"
      class="eliv-shov-act eliv-shov-act-del"
      data-tone="danger"
      aria-label="Delete session"
      title="Delete session…"
      onclick={() => act(() => store.requestDeleteSession(session.id))}
    >
      <Icon name="trash" />
    </button>
  </div>
</div>
