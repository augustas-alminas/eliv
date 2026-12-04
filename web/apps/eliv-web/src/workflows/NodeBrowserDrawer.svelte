<script lang="ts">
  import { Button, Icon } from 'veil-ui';
  import {
    canConnectTypes,
    compareCategories,
    filterCatalogForConnection,
    formatPortDisplayLabel,
    formatPortTypeLabel,
    groupCatalogNodes,
    matchesPortTypeStrictly,
    sortCatalogNodes,
    type CanvasPoint,
    type InputSpec,
    type NodeDescriptor,
    type OutputSpec,
    type WorkflowCatalogSnapshot,
  } from '$core';
  import type { WireDragState } from './canvas-control.svelte';
  import NodePreviewCard from './NodePreviewCard.svelte';

  const BROWSER_MAX_W = 860;
  const BROWSER_MAX_H = 560;

  let {
    open = $bindable(false),
    catalog,
    connectionFilter = null,
    sourceNodeLabel = '',
    anchorScreen = null,
    onPick,
  }: {
    open?: boolean;
    catalog: WorkflowCatalogSnapshot | null;
    connectionFilter?: WireDragState | null;
    sourceNodeLabel?: string;
    anchorScreen?: CanvasPoint | null;
    onPick: (desc: NodeDescriptor) => void;
  } = $props();

  let query = $state('');
  let activeCategory = $state<string>('All');
  let focusedKind = $state<string | null>(null);
  let showAllOverride = $state(false);
  let searchEl = $state<HTMLInputElement | null>(null);
  let listEl = $state<HTMLDivElement | null>(null);

  $effect(() => {
    if (open) {
      query = '';
      activeCategory = 'All';
      focusedKind = null;
      showAllOverride = false;
      requestAnimationFrame(() => searchEl?.focus());
    }
  });

  const activeFilter = $derived(showAllOverride ? null : connectionFilter);

  function matchedAutoInput(desc: NodeDescriptor): InputSpec | null {
    if (connectionFilter === null || connectionFilter.side !== 'from_output') return null;
    const ins = desc.inputs.filter((i) => i.mode !== 'policy_static');
    const strictWire = ins.find(
      (i) => i.mode === 'wire_only' && matchesPortTypeStrictly(connectionFilter.typeId, i.type_id, catalog),
    );
    if (strictWire !== undefined) return strictWire;
    const strictAny = ins.find((i) => matchesPortTypeStrictly(connectionFilter.typeId, i.type_id, catalog));
    if (strictAny !== undefined) return strictAny;
    if (!showAllOverride) return null;
    const coercedWire = ins.find(
      (i) => i.mode === 'wire_only' && canConnectTypes(connectionFilter.typeId, i.type_id, catalog),
    );
    return coercedWire ?? ins.find((i) => canConnectTypes(connectionFilter.typeId, i.type_id, catalog)) ?? null;
  }

  function matchedAutoOutput(desc: NodeDescriptor): OutputSpec | null {
    if (connectionFilter === null || connectionFilter.side !== 'from_input') return null;
    const strict = desc.outputs.find((o) => matchesPortTypeStrictly(o.type_id, connectionFilter.typeId, catalog));
    if (strict !== undefined) return strict;
    if (!showAllOverride && connectionFilter.typeId !== 'json') return null;
    return desc.outputs.find((o) => canConnectTypes(o.type_id, connectionFilter.typeId, catalog)) ?? null;
  }

  const baseNodes = $derived.by((): readonly NodeDescriptor[] => {
    if (catalog === null) return [];
    if (activeFilter !== null) {
      const compat = sortCatalogNodes(filterCatalogForConnection(catalog, activeFilter.side, activeFilter.typeId));
      return compat.toSorted((a, b) => {
        const aWire = matchedAutoInput(a)?.mode === 'wire_only' ? 1 : 0;
        const bWire = matchedAutoInput(b)?.mode === 'wire_only' ? 1 : 0;
        return bWire - aWire;
      });
    }
    return sortCatalogNodes(catalog.nodes.filter((n) => n.kind !== 'subgraph.input' && n.kind !== 'subgraph.output'));
  });

  const categories = $derived.by(() => {
    const counts = new Map<string, number>();
    for (const n of baseNodes) counts.set(n.category, (counts.get(n.category) ?? 0) + 1);
    const ordered = [...counts.entries()]
      .toSorted((a, b) => compareCategories(a[0], b[0]))
      .map(([name, count]) => ({ name, count }));
    return [{ name: 'All', count: baseNodes.length }, ...ordered];
  });

  const filteredNodes = $derived.by(() => {
    const q = query.trim().toLowerCase();
    return baseNodes.filter((n) => {
      if (activeCategory !== 'All' && n.category !== activeCategory) return false;
      if (q === '') return true;
      return (
        n.label.toLowerCase().includes(q) ||
        n.kind.toLowerCase().includes(q) ||
        n.category.toLowerCase().includes(q) ||
        (n.subcategory?.toLowerCase().includes(q) ?? false) ||
        n.description.toLowerCase().includes(q)
      );
    });
  });

  const groupedView = $derived(activeCategory === 'All' && query.trim() === '' && activeFilter === null);
  const groupedNodes = $derived(groupedView ? groupCatalogNodes(filteredNodes) : []);
  const focusedNode = $derived(filteredNodes.find((n) => n.kind === focusedKind) ?? filteredNodes[0] ?? null);

  const popoverPos = $derived.by(() => {
    const w = Math.min(BROWSER_MAX_W, globalThis.innerWidth - 32);
    const h = Math.min(BROWSER_MAX_H, globalThis.innerHeight - 48);
    if (anchorScreen === null) {
      return {
        left: Math.max(16, Math.round((globalThis.innerWidth - w) / 2)),
        top: Math.max(24, Math.round((globalThis.innerHeight - h) / 2)),
      };
    }
    const left = Math.max(16, Math.min(globalThis.innerWidth - w - 16, Math.round(anchorScreen.x + 12)));
    const top = Math.max(24, Math.min(globalThis.innerHeight - h - 24, Math.round(anchorScreen.y - 44)));
    return { left, top };
  });

  function scrollFocusedIntoView(kind: string): void {
    requestAnimationFrame(() => {
      const target = listEl?.querySelector<HTMLElement>(`[data-kind="${CSS.escape(kind)}"]`);
      target?.scrollIntoView({ block: 'nearest' });
    });
  }

  function onKeyDown(event: KeyboardEvent): void {
    if (event.key === 'Escape') {
      open = false;
      return;
    }
    if (filteredNodes.length === 0) return;
    const idx = Math.max(0, filteredNodes.findIndex((n) => n.kind === focusedNode?.kind));
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      const next = filteredNodes[(idx + 1) % filteredNodes.length];
      if (next !== undefined) {
        focusedKind = next.kind;
        scrollFocusedIntoView(next.kind);
      }
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      const prev = filteredNodes[(idx - 1 + filteredNodes.length) % filteredNodes.length];
      if (prev !== undefined) {
        focusedKind = prev.kind;
        scrollFocusedIntoView(prev.kind);
      }
    } else if (event.key === 'Enter' && focusedNode !== null) {
      event.preventDefault();
      onPick(focusedNode);
      open = false;
    }
  }

  function metaHintOf(desc: NodeDescriptor): string | null {
    if (connectionFilter !== null) {
      const autoIn = matchedAutoInput(desc);
      if (autoIn !== null) return `→ ${formatPortDisplayLabel(autoIn, 'input')}`;
      const autoOut = matchedAutoOutput(desc);
      if (autoOut !== null) return `${formatPortDisplayLabel(autoOut, 'output')} →`;
    }
    if (groupedView) return desc.subcategory ?? null;
    if (activeCategory === 'All') {
      return desc.subcategory !== undefined && desc.subcategory !== null
        ? `${desc.category} · ${desc.subcategory}`
        : desc.category;
    }
    return desc.subcategory ?? null;
  }

  const wireSourcePortDisplay = $derived.by(() => {
    if (connectionFilter === null) return '';
    return formatPortDisplayLabel(
      { id: connectionFilter.portId, label: connectionFilter.portId, type_id: connectionFilter.typeId },
      connectionFilter.side === 'from_output' ? 'output' : 'input',
    );
  });
</script>

{#snippet nodeOption(desc: NodeDescriptor)}
  {@const hint = metaHintOf(desc)}
  <button
    type="button"
    role="option"
    aria-selected={focusedNode?.kind === desc.kind}
    class="eliv-wf-browser-item"
    data-kind={desc.kind}
    data-active={focusedNode?.kind === desc.kind ? '' : undefined}
    onmouseenter={() => (focusedKind = desc.kind)}
    onfocus={() => (focusedKind = desc.kind)}
    onclick={() => {
      onPick(desc);
      open = false;
    }}
  >
    <span class="eliv-wf-browser-item-label">{desc.label}</span>
    {#if hint !== null}
      <span class="eliv-wf-browser-item-meta">{hint}</span>
    {/if}
  </button>
{/snippet}

{#if open}
  <div
    class="eliv-wf-browser-scrim"
    data-dim={anchorScreen === null ? '' : undefined}
    role="presentation"
    onclick={(e) => {
      if (e.target === e.currentTarget) open = false;
    }}
  >
    <div
      class="eliv-wf-browser-modal"
      style:left={`${String(popoverPos.left)}px`}
      style:top={`${String(popoverPos.top)}px`}
      role="dialog"
      aria-modal="true"
      aria-label="Add workflow node"
      tabindex="-1"
      onkeydown={onKeyDown}
    >
      {#if connectionFilter !== null}
        <div class="eliv-wf-browser-wire-bar">
          <span>
            {connectionFilter.typeId === 'flow' ? 'Connecting run flow' : 'Connecting'}
            {connectionFilter.side === 'from_output' ? 'from' : 'to'}
            <strong>{sourceNodeLabel || connectionFilter.nodeId}.{wireSourcePortDisplay}</strong>
            ({formatPortTypeLabel(connectionFilter.typeId).toUpperCase()})
          </span>
          <Button variant="ghost" size="sm" onclick={() => (showAllOverride = !showAllOverride)}>
            {showAllOverride
              ? `Matching ${formatPortTypeLabel(connectionFilter.typeId)} only`
              : 'Show all nodes'}
          </Button>
        </div>
      {/if}

      <div class="eliv-wf-browser-head">
        <Icon name="search" />
        <input
          bind:this={searchEl}
          class="eliv-wf-browser-search"
          type="search"
          aria-label="Search nodes"
          placeholder="Search triggers, agents, tools, logic, outputs…"
          bind:value={query}
        />
        <span class="eliv-wf-count">{String(filteredNodes.length)}</span>
        <Button variant="ghost" size="sm" icon="x" label="Close node browser" onclick={() => (open = false)} />
      </div>

      <div class="eliv-wf-browser-body">
        <nav class="eliv-wf-browser-cats" aria-label="Node categories">
          {#each categories as cat (cat.name)}
            <button
              type="button"
              class="eliv-wf-browser-cat"
              data-cat={cat.name}
              data-active={activeCategory === cat.name ? '' : undefined}
              onclick={() => (activeCategory = cat.name)}
            >
              <span class="eliv-wf-browser-cat-lead">
                <span class="eliv-wf-browser-cat-bar"></span>
                <span>{cat.name}</span>
              </span>
              <span class="eliv-wf-count">{String(cat.count)}</span>
            </button>
          {/each}
        </nav>

        <div bind:this={listEl} class="eliv-wf-browser-list" role="listbox" aria-label="Available nodes">
          {#if filteredNodes.length === 0}
            <p class="eliv-wf-sub" style:padding="12px">No matching nodes.</p>
          {:else if groupedView}
            {#each groupedNodes as group (group.category)}
              <div class="eliv-wf-browser-group-head" data-cat={group.category}>
                <span class="eliv-wf-browser-cat-bar"></span>
                <span>{group.category}</span>
              </div>
              {#each group.nodes as desc (desc.kind)}
                {@render nodeOption(desc)}
              {/each}
            {/each}
          {:else}
            {#each filteredNodes as desc (desc.kind)}
              {@render nodeOption(desc)}
            {/each}
          {/if}
        </div>

        <div class="eliv-wf-browser-preview">
          {#if focusedNode !== null}
            <NodePreviewCard
              node={focusedNode}
              {catalog}
              variant="panel"
              autoInput={matchedAutoInput(focusedNode)}
              autoOutput={matchedAutoOutput(focusedNode)}
            />
          {:else}
            <p class="eliv-wf-sub">Select a node to inspect its inputs, outputs, and behavior.</p>
          {/if}
        </div>
      </div>

      <footer class="eliv-wf-browser-foot">
        <span>
          <span class="eliv-wf-kbd">↑↓</span> select · <span class="eliv-wf-kbd">Enter</span> add ·
          <span class="eliv-wf-kbd">Esc</span> close
        </span>
        <div class="eliv-wf-row">
          <Button variant="ghost" size="sm" onclick={() => (open = false)}>Close</Button>
          {#if focusedNode !== null}
            <Button
              variant="primary"
              size="sm"
              icon="plus"
              onclick={() => {
                onPick(focusedNode);
                open = false;
              }}
            >
              {activeFilter !== null ? `Add & wire ${focusedNode.label}` : `Insert ${focusedNode.label}`}
            </Button>
          {/if}
        </div>
      </footer>
    </div>
  </div>
{/if}
