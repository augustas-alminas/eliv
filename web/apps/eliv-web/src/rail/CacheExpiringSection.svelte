<script lang="ts">
  import { Badge } from 'veil-ui';
  import { formatCacheRemaining, useWorkbench, type ExpiringSession, type SessionView } from '$core';
  import SessionCard from './SessionCard.svelte';

  let {
    items,
    flat,
    nowMs,
    activeMenuSessionId = null,
    oncontext,
    onopenmenu,
  }: {
    items: readonly ExpiringSession[];
    flat: boolean;
    nowMs: number;
    activeMenuSessionId?: string | null;
    oncontext: (event: MouseEvent, session: SessionView, beginRename: () => void) => void;
    onopenmenu: (anchor: HTMLElement, session: SessionView, beginRename: () => void) => void;
  } = $props();

  const store = useWorkbench();
</script>

{#if items.length > 0}
  <section class="eliv-rail-split" aria-label="Expiring prompt caches">
    <button
      class="eliv-rail-split-head"
      type="button"
      aria-expanded={store.expiringOpen}
      onclick={() => (store.expiringOpen = !store.expiringOpen)}
    >
      <span class="eliv-rail-split-title">
        <span class="eliv-rail-split-dot" data-tone="warn"></span>
        Cache expiring
      </span>
      <Badge value={items.length} tone="accent" />
    </button>
    <div class="eliv-rail-collapse" data-closed={store.expiringOpen ? undefined : ''} inert={!store.expiringOpen}>
      <div class="eliv-rail-collapse-inner">
        <div class="eliv-rail-split-list">
          {#each items as item (item.session.id)}
            <SessionCard
              session={item.session}
              {nowMs}
              {flat}
              selected={store.view === 'terminal' && store.selectedSessionId === item.session.id}
              menuOpen={activeMenuSessionId === item.session.id}
              projectName={store.projectById.get(item.session.project_id)?.name}
              childrenRuns={store.childrenByParent.get(item.session.id) ?? []}
              cacheCountdown={formatCacheRemaining(item.remainingMs)}
              onDismissCache={() => store.cacheWarnings.dismiss(item.session.id, item.session.last_activity_at)}
              {oncontext}
              {onopenmenu}
            />
          {/each}
        </div>
      </div>
    </div>
  </section>
{/if}
