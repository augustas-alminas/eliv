<script lang="ts">
  import { Button, Dialog, Search, Tag } from 'veil-ui';
  import { filterCatalogForConnection, type NodeDescriptor, type WorkflowCatalogSnapshot } from '$core';
  import type { WireDragState } from './canvas-control.svelte';

  let {
    open = $bindable(false),
    catalog,
    connectionFilter = null,
    onPick,
  }: {
    open?: boolean;
    catalog: WorkflowCatalogSnapshot | null;
    connectionFilter?: WireDragState | null;
    onPick: (desc: NodeDescriptor) => void;
  } = $props();

  let query = $state('');
  let activeCategory = $state<string>('All');
  let focusedKind = $state<string | null>(null);

  const baseNodes = $derived.by((): readonly NodeDescriptor[] => {
    if (catalog === null) return [];
    if (connectionFilter !== null) {
      return filterCatalogForConnection(catalog, connectionFilter.side, connectionFilter.typeId);
    }
    return catalog.nodes.filter((n) => n.kind !== 'subgraph.input' && n.kind !== 'subgraph.output');
  });

  const categories = $derived.by(() => {
    const set = new Set<string>(['All']);
    for (const n of baseNodes) set.add(n.category);
    return [...set];
  });

  const filteredNodes = $derived.by(() => {
    const q = query.trim().toLowerCase();
    return baseNodes.filter((n) => {
      if (activeCategory !== 'All' && n.category !== activeCategory) return false;
      if (q === '') return true;
      return (
        n.label.toLowerCase().includes(q) ||
        n.kind.toLowerCase().includes(q) ||
        n.description.toLowerCase().includes(q)
      );
    });
  });

  const focusedNode = $derived(
    filteredNodes.find((n) => n.kind === focusedKind) ?? filteredNodes[0] ?? null,
  );
</script>

<Dialog
  bind:open
  title={connectionFilter === null ? 'Add node' : `Compatible with ${connectionFilter.typeId}`}
>
  <div style:display="flex" style:flex-direction="column" style:gap="10px">
    <Search bind:value={query} label="Search nodes" placeholder="Search triggers, agents, tools, actions…" />

    <div class="eliv-wf-browser">
      <div class="eliv-wf-browser-col">
        {#each categories as cat (cat)}
          <button
            type="button"
            class="eliv-wf-nav-btn"
            data-active={activeCategory === cat ? '' : undefined}
            onclick={() => (activeCategory = cat)}
          >
            {cat}
          </button>
        {/each}
      </div>

      <div class="eliv-wf-browser-col">
        {#each filteredNodes as desc (desc.kind)}
          <button
            type="button"
            class="eliv-wf-nav-btn"
            data-active={focusedNode?.kind === desc.kind ? '' : undefined}
            onmouseenter={() => (focusedKind = desc.kind)}
            onclick={() => {
              onPick(desc);
              open = false;
            }}
          >
            <span>{desc.label}</span>
          </button>
        {/each}
      </div>

      <div class="eliv-wf-browser-col">
        {#if focusedNode !== null}
          <div class="eliv-wf-row-between">
            <strong>{focusedNode.label}</strong>
            <Tag face="mono">{focusedNode.kind}</Tag>
          </div>
          <p class="eliv-wf-sub">{focusedNode.description}</p>
          {#if focusedNode.doc_bullets.length > 0}
            <ul style:margin="6px 0" style:padding-left="16px">
              {#each focusedNode.doc_bullets as bullet (bullet)}
                <li class="eliv-wf-sub">{bullet}</li>
              {/each}
            </ul>
          {/if}
        {:else}
          <p class="eliv-wf-sub">No matching nodes.</p>
        {/if}
      </div>
    </div>
  </div>
  {#snippet foot()}
    <Button variant="secondary" onclick={() => (open = false)}>Close</Button>
    {#if focusedNode !== null}
      <Button
        variant="primary"
        icon="plus"
        onclick={() => {
          onPick(focusedNode);
          open = false;
        }}
      >
        Insert {focusedNode.label}
      </Button>
    {/if}
  {/snippet}
</Dialog>
