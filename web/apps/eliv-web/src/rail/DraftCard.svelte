<script lang="ts">
  import { Icon, useToaster } from 'veil-ui';
  import {
    canRestoreDiscardedDraft,
    discardDraftMessage,
    draftLabel,
    HarnessMark,
    projectMonogram,
    projectTone,
    useWorkbench,
    type DraftRecord,
  } from '$core';
  import { compactAge } from './rail-time';
  import './draft-card.css';

  let {
    draft,
    selected = false,
    nowMs = Date.now(),
  }: {
    draft: DraftRecord;
    selected?: boolean;
    nowMs?: number;
  } = $props();

  const store = useWorkbench();
  const toaster = useToaster();

  const projectName = $derived(store.projectById.get(draft.project_id)?.name ?? draft.project_id);
  const profile = $derived(store.profiles.find((p) => p.name === draft.profile_name));
  const title = $derived(draftLabel(draft));

  function open(): void {
    store.drafts.open(store, draft.id);
  }

  function discard(event: MouseEvent): void {
    event.stopPropagation();
    void store.drafts.discard(draft.id).then((removed) => {
      if (removed === null) return;
      const message = discardDraftMessage(removed);
      if (!canRestoreDiscardedDraft(removed)) {
        toaster.show(message);
        return;
      }
      toaster.show(message, {
        label: 'Undo',
        act: () => void store.drafts.restore(removed),
      });
    });
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_to_interactive_role -->
<div
  class="eliv-card"
  role="button"
  tabindex="0"
  data-flat=""
  data-selected={selected ? '' : undefined}
  title={title}
  onclick={open}
  onkeydown={(event) => {
    if (event.key !== 'Enter' && event.key !== ' ') return;
    event.preventDefault();
    open();
  }}
>
  <div class="eliv-card-proj-row">
    <span class="eliv-card-mono" data-tone={projectTone(draft.project_id)} title={projectName}>
      {projectMonogram(projectName)}
    </span>
    <span class="eliv-card-proj">{projectName}</span>
    <span class="eliv-card-time">{compactAge(draft.updated_at, nowMs)}</span>
  </div>

  <div class="eliv-card-top">
    <span class="eliv-card-draft-mark" title="Draft, not started yet">
      <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35" aria-hidden="true">
        <path d="M9.5 2.5H4a1.5 1.5 0 0 0-1.5 1.5v8A1.5 1.5 0 0 0 4 13.5h8a1.5 1.5 0 0 0 1.5-1.5V6.5" />
        <path d="M11.2 2.3a1.1 1.1 0 0 1 1.55 1.55L7.6 9l-2.1.55.55-2.1Z" />
      </svg>
    </span>
    <span class="eliv-card-title">{title}</span>
    {#if profile !== undefined}
      <span class="eliv-card-mark" title={profile.name}>
        <HarnessMark harness={profile.harness} size="sm" badge={store.profileBadges.get(profile.name)} />
      </span>
    {/if}
    <button
      class="eliv-card-draft-x"
      type="button"
      aria-label="Discard draft"
      title="Discard draft"
      onclick={discard}
      onkeydown={(event) => {
        if (event.key === 'Enter' || event.key === ' ') event.stopPropagation();
      }}><Icon name="x" /></button
    >
  </div>
</div>
