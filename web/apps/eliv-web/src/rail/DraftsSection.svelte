<script lang="ts">
  import { Badge } from 'veil-ui';
  import { filterDrafts, useWorkbench } from '$core';
  import DraftCard from './DraftCard.svelte';

  let {
    search,
    nowMs,
  }: {
    /** The rail's search box: drafts are narrowed by it like sessions are. */
    search: string;
    nowMs: number;
  } = $props();

  const store = useWorkbench();
  let open = $state(true);

  // A state filter (Compacted) names sessions only, so drafts step aside for it.
  const drafts = $derived(
    store.railStateFilter === null
      ? filterDrafts(store.drafts.list, store.railProjectFilter, search, (id) => store.projectById.get(id)?.name)
      : [],
  );
</script>

{#if drafts.length > 0}
  <section class="eliv-rail-split" aria-label="Drafts">
    <button class="eliv-rail-split-head" type="button" aria-expanded={open} onclick={() => (open = !open)}>
      <span class="eliv-rail-split-title">Drafts</span>
      <Badge value={drafts.length} />
    </button>
    <div class="eliv-rail-collapse" data-closed={open ? undefined : ''} inert={!open}>
      <div class="eliv-rail-collapse-inner">
        <div class="eliv-rail-split-list">
          {#each drafts as draft (draft.id)}
            <DraftCard
              {draft}
              {nowMs}
              selected={store.view === 'draft' && store.drafts.activeId === draft.id}
            />
          {/each}
        </div>
      </div>
    </div>
  </section>
{/if}
