<script lang="ts">
  import { Icon, Spinner, useHoverCard } from 'veil-ui';
  import {
    CompactedMark,
    delegationStatePresentation,
    HarnessMark,
    isActiveChild,
    isCompacted,
    isDefaultReadySession,
    isStoppedIdleSession,
    orderChildren,
    prChecksTone,
    primaryPullRequest,
    projectMonogram,
    projectTone,
    sessionStatusPresentation,
    sessionWorkLine,
    summarizeChildCounts,
    useWorkbench,
    type SessionView,
  } from '$core';
  import { compactAge } from './rail-time';
  import SessionHoverPreview from './SessionHoverPreview.svelte';
  import './session-card.css';

  const DEFAULT_BRANCHES = new Set(['main', 'master']);
  const COMPACTED_TIP = 'Compacted, with nothing asked since';

  let {
    session,
    selected = false,
    compact = false,
    flat = false,
    projectName,
    childrenRuns = [],
    nowMs = Date.now(),
    cacheCountdown,
    onDismissCache,
    oncontext,
  }: {
    session: SessionView;
    selected?: boolean;
    compact?: boolean;
    flat?: boolean;
    projectName?: string | undefined;
    childrenRuns?: readonly SessionView[];
    nowMs?: number;
    cacheCountdown?: string | undefined;
    onDismissCache?: (() => void) | undefined;
    oncontext?: (event: MouseEvent, session: SessionView, beginRename: () => void) => void;
  } = $props();

  const store = useWorkbench();
  const hover = useHoverCard();

  let renaming = $state(false);
  let draft = $state('');
  let renameReady = false;

  const statusInfo = $derived(
    session.kind === 'delegated'
      ? delegationStatePresentation(session)
      : sessionStatusPresentation(session.status, session.pty_alive),
  );
  let showAllChildren = $state(false);
  const allChildren = $derived(orderChildren(childrenRuns));
  const activeChildren = $derived(allChildren.filter((c) => isActiveChild(c)));
  const listedChildren = $derived(showAllChildren ? allChildren : activeChildren);
  const canExpandChildren = $derived(activeChildren.length < allChildren.length);
  const childSummary = $derived(summarizeChildCounts(childrenRuns));
  const childToggleTitle = $derived(
    showAllChildren ? 'Show only active delegations' : `Show all ${String(allChildren.length)} delegations`,
  );

  function toggleChildren(event: MouseEvent): void {
    event.stopPropagation();
    hover.close();
    showAllChildren = !showAllChildren;
  }

  function keepKeyInside(event: KeyboardEvent): void {
    if (event.key === 'Enter' || event.key === ' ') event.stopPropagation();
  }
  const work = $derived(sessionWorkLine(session));
  const hasDiff = $derived(work !== null && (work.insertions > 0 || work.deletions > 0));
  const extraTasks = $derived(work?.extra ?? 0);
  const pr = $derived(primaryPullRequest(session));
  // A repo's main/master says nothing, and an open PR names a branch better than the branch does; a wrapper session's
  // task always shows.
  const visibleBranch = $derived.by((): string | null => {
    const label = work?.label ?? null;
    if (label === null || work?.source !== 'repo') return label;
    return DEFAULT_BRANCHES.has(label.toLowerCase()) || pr !== null ? null : label;
  });
  // Changes made on main/master get a commit glyph in place of the name: work sitting directly on the main line.
  const trunkBranch = $derived(
    visibleBranch === null && pr === null && hasDiff && work?.source === 'repo' ? work.label : null,
  );
  const isFlatRow = $derived(flat && !compact);
  const subagentCount = $derived(session.active_subagents ?? 0);
  const unreadDone = $derived(!compact && store.unread.has(session.id));
  const compacted = $derived(isCompacted(session));
  const isLiveReady = $derived(!compact && isDefaultReadySession(session));
  const isStoppedIdle = $derived(!compact && isStoppedIdleSession(session));
  const isWorking = $derived(!compact && statusInfo.live && statusInfo.tone !== 'warn');
  const attentionTone = $derived(
    !compact && (statusInfo.tone === 'warn' || statusInfo.tone === 'fail') ? statusInfo.tone : undefined,
  );
  const attentionLabel = $derived(attentionTone === 'warn' ? 'Waiting' : statusInfo.label);
  const showLivePip = $derived(isLiveReady && cacheCountdown === undefined && !unreadDone);
  const hasSubMeta = $derived(
    !compact &&
      ((!isFlatRow && projectName !== undefined) ||
        visibleBranch !== null ||
        hasDiff ||
        pr !== null ||
        subagentCount > 0 ||
        childSummary !== ''),
  );
  const resolvedProject = $derived(projectName ?? store.projectById.get(session.project_id)?.name ?? session.project_id);
  const monogram = $derived(projectMonogram(resolvedProject));
  const badgeTone = $derived(projectTone(session.project_id));
  const ageLabel = $derived(compactAge(session.last_activity_at, nowMs));

  function beginRename(): void {
    hover.close();
    renameReady = false;
    draft = session.title;
    renaming = true;
  }

  function commitRename(): void {
    if (!renaming) return;
    renaming = false;
    renameReady = false;
    const trimmed = draft.trim();
    if (trimmed !== '' && trimmed !== session.title) void store.renameSession(session.id, trimmed);
  }

  function focusRename(node: HTMLInputElement): () => void {
    node.focus();
    node.select();
    const raf = requestAnimationFrame(() => {
      if (node.isConnected) {
        node.focus();
        node.select();
        renameReady = true;
      }
    });
    return () => {
      cancelAnimationFrame(raf);
      renameReady = false;
    };
  }

  function handleKey(event: KeyboardEvent): void {
    if (renaming) return;
    if (event.key === 'F2') {
      event.preventDefault();
      beginRename();
    } else if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      hover.close();
      store.selectSession(session.id);
    }
  }
</script>

{#snippet hoverPreview()}
  <SessionHoverPreview
    {session}
    projectName={resolvedProject}
    projectRoot={store.projectById.get(session.project_id)?.root_path ?? null}
    childrenRuns={allChildren}
    {nowMs}
    onRename={beginRename}
  />
{/snippet}

{#snippet cardStatus()}
  {#if isWorking}
    <Spinner size="sm" tone={statusInfo.tone === 'info' ? 'info' : 'neutral'} label={statusInfo.label} />
  {:else if attentionTone !== undefined}
    <span class="eliv-card-attn" data-tone={attentionTone} title={statusInfo.label}>
      <Icon name={attentionTone === 'warn' ? 'alert' : 'circle-x'} />{attentionLabel}
    </span>
  {:else if cacheCountdown !== undefined}
    <span class="eliv-card-cache" title="Prompt cache expiring soon">
      <Icon name="clock" />{cacheCountdown}
    </span>
    {#if onDismissCache !== undefined}
      <button
        class="eliv-card-cache-x"
        type="button"
        aria-label="Dismiss cache warning"
        title="Dismiss cache warning"
        onclick={(event) => {
          event.stopPropagation();
          hover.close();
          onDismissCache();
        }}
        onkeydown={keepKeyInside}><Icon name="x" /></button
      >
    {/if}
  {:else if unreadDone}
    <span class="eliv-card-done" title="Finished turn — click to review"><Icon name="check" />Done</span>
  {:else if compacted}
    <CompactedMark label={COMPACTED_TIP} />
  {/if}
  {#if showLivePip}
    <span class="eliv-card-live" role="img" aria-label="Live terminal" title="Live terminal · Ready"></span>
  {/if}
{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_element_to_interactive_role -->
<div
  class="eliv-card"
  role="button"
  tabindex="0"
  data-selected={selected ? '' : undefined}
  data-unread={unreadDone ? '' : undefined}
  data-attention={attentionTone}
  data-stopped={isStoppedIdle ? '' : undefined}
  data-compact={compact ? '' : undefined}
  data-flat={isFlatRow ? '' : undefined}
  onpointerenter={(event) => {
    if (event.pointerType !== 'touch' && !renaming) {
      hover.enter(event.currentTarget, hoverPreview, { side: 'right', align: 'start' });
    }
  }}
  onpointerleave={() => hover.leave()}
  onpointerdown={() => hover.close()}
  onclick={() => {
    if (!renaming) {
      hover.close();
      store.selectSession(session.id);
    }
  }}
  oncontextmenu={(event) => {
    hover.close();
    oncontext?.(event, session, beginRename);
  }}
  onkeydown={handleKey}
>
  {#if isFlatRow}
    <div class="eliv-card-proj-row">
      <span class="eliv-card-mono" data-tone={badgeTone} title={resolvedProject}>{monogram}</span>
      <span class="eliv-card-proj">{resolvedProject}</span>
      {@render cardStatus()}
      <span class="eliv-card-time">{ageLabel}</span>
    </div>
  {/if}

  <div class="eliv-card-top">
    {#if compact}
      <span class="eliv-card-mono" data-tone={badgeTone} title={resolvedProject}>{monogram}</span>
    {/if}

    {#if renaming}
      <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
      <input
        class="eliv-card-rename"
        bind:value={draft}
        spellcheck="false"
        aria-label="Rename session"
        {@attach focusRename}
        onclick={(event) => event.stopPropagation()}
        onblur={() => {
          if (renameReady) commitRename();
        }}
        onkeydown={(event) => {
          if (event.key === 'Enter') commitRename();
          else if (event.key === 'Escape') renaming = false;
        }}
      />
    {:else}
      <span class="eliv-card-title">{session.title}</span>
      {#if !isFlatRow && !compact}
        {@render cardStatus()}
      {/if}
      {#if !compact && (!isFlatRow || !hasSubMeta)}
        <span class="eliv-card-mark" title={session.profile_name}>
          <HarnessMark harness={session.harness} size="sm" badge={store.profileBadges.get(session.profile_name)} />
        </span>
      {:else if compact && childrenRuns.length > 0}
        <button
          class="eliv-card-profile"
          type="button"
          aria-expanded={showAllChildren}
          title={`${childSummary} — ${childToggleTitle.toLowerCase()}`}
          onclick={toggleChildren}
          onkeydown={keepKeyInside}>{childrenRuns.length} delegated</button
        >
      {/if}
      {#if !isFlatRow}
        <span class="eliv-card-time">{ageLabel}</span>
      {/if}
    {/if}
  </div>

  {#if hasSubMeta}
    <div class="eliv-card-sub">
      {#if !isFlatRow && projectName !== undefined}
        <span class="eliv-card-proj">{projectName}</span>
      {/if}
      {#if visibleBranch !== null}
        <span class="eliv-card-branch" title={visibleBranch}>
          <Icon name="branch" />
          <span class="eliv-card-branch-name">{visibleBranch}</span>
          {#if extraTasks > 0}<span class="eliv-card-branch-more">+{extraTasks}</span>{/if}
        </span>
      {:else if trunkBranch !== null}
        <span class="eliv-card-branch" title={`On ${trunkBranch}`}>
          <Icon name="commit" label={`On ${trunkBranch}`} />
        </span>
      {/if}
      {#if pr !== null}
        <span class="eliv-card-pr" title={pr.title}>
          {#if pr.checks !== 'none'}<span class="eliv-card-pr-dot" data-tone={prChecksTone(pr.checks)}></span>{/if}#{pr.number}
        </span>
      {/if}
      {#if hasDiff}
        <span class="eliv-card-diff">
          <span class="eliv-card-ins">+{work?.insertions ?? 0}</span>
          <span class="eliv-card-del">-{work?.deletions ?? 0}</span>
        </span>
      {/if}
      {#if subagentCount > 0}
        <span class="eliv-card-subagents" title="Active harness subagents">
          {subagentCount} {subagentCount === 1 ? 'subagent' : 'subagents'}
        </span>
      {/if}
      {#if childSummary !== '' && canExpandChildren}
        <button
          class="eliv-card-del-sum"
          type="button"
          aria-expanded={showAllChildren}
          title={childToggleTitle}
          onclick={toggleChildren}
          onkeydown={keepKeyInside}>{childSummary}</button
        >
      {:else if childSummary !== ''}
        <span class="eliv-card-del-sum">{childSummary}</span>
      {/if}
      {#if isFlatRow}
        <span class="eliv-card-mark eliv-card-mark-end" title={session.profile_name}>
          <HarnessMark harness={session.harness} size="sm" badge={store.profileBadges.get(session.profile_name)} />
        </span>
      {/if}
    </div>
  {/if}

  {#if listedChildren.length > 0}
    <div class="eliv-card-children">
      {#each listedChildren as child (child.id)}
        {@const childInfo = delegationStatePresentation(child)}
        {@const childQueued = child.delegation?.queued_messages ?? 0}
        {@const childSelected = store.view === 'terminal' && store.selectedSessionId === child.id}
        <button
          class="eliv-card-child"
          type="button"
          data-selected={childSelected ? '' : undefined}
          title={`${child.title} (${childInfo.label})`}
          onclick={(event) => {
            event.stopPropagation();
            hover.close();
            store.selectSession(child.id);
          }}
          onkeydown={keepKeyInside}
          oncontextmenu={(event) => {
            event.stopPropagation();
            hover.close();
            oncontext?.(event, child, () => {});
          }}
        >
          {#if childInfo.live && childInfo.tone !== 'warn'}
            <Spinner size="xs" tone={childInfo.tone === 'info' ? 'info' : 'neutral'} />
          {:else if childInfo.tone === 'warn'}
            <span class="eliv-card-child-icon" data-tone="warn"><Icon name="alert" /></span>
          {:else if childInfo.tone === 'fail'}
            <span class="eliv-card-child-icon" data-tone="fail"><Icon name="circle-x" /></span>
          {/if}
          <span class="eliv-card-child-title">{child.title}</span>
          <span class="eliv-card-mark" title={child.profile_name}>
            <HarnessMark harness={child.harness} size="sm" badge={store.profileBadges.get(child.profile_name)} />
          </span>
          {#if childQueued > 0}
            <span class="eliv-card-child-q">{childQueued}q</span>
          {:else}
            <span class="eliv-card-child-state" data-tone={childInfo.tone}>{childInfo.label}</span>
          {/if}
        </button>
      {/each}
    </div>
  {/if}
</div>
