<script lang="ts">
  import { Icon, Spinner, useHoverCard } from 'veil-ui';
  import { delegationStatePresentation, HarnessMark, useWorkbench, type SessionView } from '$core';

  let {
    children,
    oncontext,
  }: {
    children: readonly SessionView[];
    oncontext?: ((event: MouseEvent, session: SessionView, beginRename: () => void) => void) | undefined;
  } = $props();

  const store = useWorkbench();
  const hover = useHoverCard();

  function keepKeyInside(event: KeyboardEvent): void {
    if (event.key === 'Enter' || event.key === ' ') event.stopPropagation();
  }
</script>

<div class="eliv-card-children">
  {#each children as child (child.id)}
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
