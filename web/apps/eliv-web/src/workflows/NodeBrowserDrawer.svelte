<script lang="ts">
  import { Button, Icon, Tag } from 'veil-ui';
  import {
    canConnectTypes,
    filterCatalogForConnection,
    portColorVar,
    type NodeDescriptor,
    type WorkflowCatalogSnapshot,
  } from '$core';
  import type { WireDragState } from './canvas-control.svelte';

  let {
    open = $bindable(false),
    catalog,
    connectionFilter = null,
    sourceNodeLabel = '',
    onPick,
  }: {
    open?: boolean;
    catalog: WorkflowCatalogSnapshot | null;
    connectionFilter?: WireDragState | null;
    sourceNodeLabel?: string;
    onPick: (desc: NodeDescriptor) => void;
  } = $props();

  let query = $state('');
  let activeCategory = $state<string>('All');
  let focusedKind = $state<string | null>(null);
  let showAllOverride = $state(false);
  let searchEl = $state<HTMLInputElement | null>(null);

  $effect(() => {
    if (open) {
      query = '';
      activeCategory = 'All';
      showAllOverride = false;
      requestAnimationFrame(() => searchEl?.focus());
    }
  });

  const activeFilter = $derived(showAllOverride ? null : connectionFilter);

  const baseNodes = $derived.by((): readonly NodeDescriptor[] => {
    if (catalog === null) return [];
    if (activeFilter !== null) {
      return filterCatalogForConnection(catalog, activeFilter.side, activeFilter.typeId);
    }
    return catalog.nodes.filter((n) => n.kind !== 'subgraph.input' && n.kind !== 'subgraph.output');
  });

  const categories = $derived.by(() => {
    const counts = new Map<string, number>([['All', baseNodes.length]]);
    for (const n of baseNodes) {
      counts.set(n.category, (counts.get(n.category) ?? 0) + 1);
    }
    return [...counts.entries()].map(([name, count]) => ({ name, count }));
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

  const focusedNode = $derived(filteredNodes.find((n) => n.kind === focusedKind) ?? filteredNodes[0] ?? null);

  function autoPortMatch(desc: NodeDescriptor, side: 'in' | 'out', typeId: string): boolean {
    if (activeFilter === null) return false;
    if (activeFilter.side === 'from_output' && side === 'in') {
      return canConnectTypes(activeFilter.typeId, typeId, catalog);
    }
    if (activeFilter.side === 'from_input' && side === 'out') {
      return canConnectTypes(typeId, activeFilter.typeId, catalog);
    }
    return false;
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
      focusedKind = filteredNodes[(idx + 1) % filteredNodes.length]?.kind ?? null;
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      focusedKind = filteredNodes[(idx - 1 + filteredNodes.length) % filteredNodes.length]?.kind ?? null;
    } else if (event.key === 'Enter' && focusedNode !== null) {
      event.preventDefault();
      onPick(focusedNode);
      open = false;
    }
  }
</script>

{#if open}
  <div
    class="eliv-wf-browser-scrim"
    role="presentation"
    onclick={(e) => {
      if (e.target === e.currentTarget) open = false;
    }}
  >
    <div
      class="eliv-wf-browser-modal"
      role="dialog"
      aria-modal="true"
      aria-label="Add workflow node"
      tabindex="-1"
      onkeydown={onKeyDown}
    >
      {#if connectionFilter !== null}
        <div class="eliv-wf-browser-wire-bar">
          <span>
            Connecting {connectionFilter.side === 'from_output' ? 'from' : 'to'}
            <strong>{sourceNodeLabel || connectionFilter.nodeId}.{connectionFilter.portId}</strong>
            ({connectionFilter.typeId.toUpperCase()})
          </span>
          <Button variant="ghost" size="sm" onclick={() => (showAllOverride = !showAllOverride)}>
            {showAllOverride ? 'Compatible only' : 'Show all'}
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
          placeholder="Search triggers, agents, tools, skills, logic, actions…"
          bind:value={query}
        />
        <span class="eliv-wf-w-area-name">{filteredNodes.length} nodes</span>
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
              <span class="eliv-wf-w-area-name">{cat.count}</span>
            </button>
          {/each}
        </nav>

        <div class="eliv-wf-browser-list" role="listbox" aria-label="Available nodes">
          {#each filteredNodes as desc (desc.kind)}
            <button
              type="button"
              role="option"
              aria-selected={focusedNode?.kind === desc.kind}
              class="eliv-wf-browser-item"
              data-active={focusedNode?.kind === desc.kind ? '' : undefined}
              onmouseenter={() => (focusedKind = desc.kind)}
              onclick={() => {
                onPick(desc);
                open = false;
              }}
            >
              <span>{desc.label}</span>
              <Tag face="mono">{desc.subcategory ?? desc.category}</Tag>
            </button>
          {/each}
        </div>

        <div class="eliv-wf-browser-preview">
          {#if focusedNode !== null}
            {@const wireIns = focusedNode.inputs.filter((i) => i.mode === 'wire_only').slice(0, 4)}
            {@const outs = focusedNode.outputs.slice(0, 4)}
            <div class="eliv-wf-mini-stage">
              <div class="eliv-wf-mini-node">
                <div class="eliv-wf-mini-head">{focusedNode.label}</div>
                <div class="eliv-wf-mini-ports">
                  <div class="eliv-wf-mini-col">
                    {#each wireIns as inp (inp.id)}
                      {@const auto = autoPortMatch(focusedNode, 'in', inp.type_id)}
                      <span class="eliv-wf-mini-port" data-auto={auto ? '' : undefined}>
                        <span
                          class="eliv-wf-mini-dot"
                          style:border-color={auto ? 'var(--vl-ok-dot)' : portColorVar(inp.type_id)}
                          style:background={auto ? 'var(--vl-ok-dot)' : undefined}
                        ></span>
                        <span>{inp.label}</span>
                      </span>
                    {/each}
                  </div>
                  <div class="eliv-wf-mini-col" data-out="">
                    {#each outs as out (out.id)}
                      {@const auto = autoPortMatch(focusedNode, 'out', out.type_id)}
                      <span class="eliv-wf-mini-port" data-auto={auto ? '' : undefined}>
                        <span>{out.label}</span>
                        <span
                          class="eliv-wf-mini-dot"
                          style:border-color={auto ? 'var(--vl-ok-dot)' : portColorVar(out.type_id)}
                          style:background={auto ? 'var(--vl-ok-dot)' : undefined}
                        ></span>
                      </span>
                    {/each}
                  </div>
                </div>
              </div>
            </div>

            <div>
              <div class="eliv-wf-card-title">{focusedNode.label}</div>
              <p class="eliv-wf-sub">{focusedNode.description}</p>
            </div>

            {#if focusedNode.doc_bullets.length > 0}
              <ul style:margin="0" style:padding-left="16px">
                {#each focusedNode.doc_bullets as bullet (bullet)}
                  <li class="eliv-wf-sub">{bullet}</li>
                {/each}
              </ul>
            {/if}

            <div class="eliv-wf-row">
              <Tag face="mono">{focusedNode.kind}</Tag>
              <Tag face="mono">{focusedNode.side_effect_level}</Tag>
            </div>
          {:else}
            <p class="eliv-wf-sub">No matching nodes.</p>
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
