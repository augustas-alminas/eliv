<script lang="ts">
  import { Badge, Button, Icon, Search } from 'veil-ui';
  import { useWorkbench, type NodeDescriptor } from '$core';

  const DRAG_MIME = 'application/x-eliv-node-kind';

  let {
    disabled = false,
    onInsertNode,
    onCollapse,
  }: {
    disabled?: boolean;
    onInsertNode: (kind: string) => void;
    onCollapse: () => void;
  } = $props();

  const store = useWorkbench();
  let query = $state('');
  let collapsedCats = $state<ReadonlySet<string>>(new Set());

  const availableNodes = $derived(
    (store.workflows.catalog?.nodes ?? []).filter((n) => n.kind !== 'subgraph.input' && n.kind !== 'subgraph.output'),
  );

  const groupedNodes = $derived.by(() => {
    const q = query.trim().toLowerCase();
    const groups = new Map<string, NodeDescriptor[]>();
    for (const desc of availableNodes) {
      if (
        q !== '' &&
        !desc.label.toLowerCase().includes(q) &&
        !desc.kind.toLowerCase().includes(q) &&
        !desc.description.toLowerCase().includes(q)
      ) {
        continue;
      }
      const list = groups.get(desc.category);
      if (list === undefined) groups.set(desc.category, [desc]);
      else list.push(desc);
    }
    return [...groups.entries()].map(([category, nodes]) => ({ category, nodes }));
  });

  const allCollapsed = $derived(
    groupedNodes.length > 0 && groupedNodes.every((group) => collapsedCats.has(group.category)),
  );

  function toggleCategory(cat: string): void {
    const next = new Set(collapsedCats);
    if (next.has(cat)) next.delete(cat);
    else next.add(cat);
    collapsedCats = next;
  }

  function toggleAllCategories(): void {
    collapsedCats = allCollapsed ? new Set() : new Set(groupedNodes.map((g) => g.category));
  }

  function onDragStart(event: DragEvent, desc: NodeDescriptor): void {
    if (disabled || event.dataTransfer === null) return;
    event.dataTransfer.setData(DRAG_MIME, desc.kind);
    event.dataTransfer.effectAllowed = 'copy';
  }
</script>

<header class="eliv-wf-studio-drawer-head">
  <div class="eliv-wf-studio-drawer-title-wrap">
    <span class="eliv-wf-inspector-title">Nodes</span>
    <Badge value={availableNodes.length} />
  </div>
  <div class="eliv-wf-studio-drawer-actions">
    <Button variant="ghost" size="sm" icon="x" label="Collapse sidebar" onclick={onCollapse} />
  </div>
</header>

<div class="eliv-wf-studio-drawer-search">
  <Search bind:value={query} label="Search nodes" placeholder="Search nodes…" />
  <div class="eliv-wf-lib-subrow">
    <span class="eliv-wf-lib-desc">{disabled ? 'Select a template to add nodes' : 'Drag onto canvas or click to add'}</span>
    {#if query.trim() === '' && groupedNodes.length > 1}
      <button type="button" class="eliv-wf-lib-toggle" onclick={toggleAllCategories}>
        {allCollapsed ? 'Expand all' : 'Collapse all'}
      </button>
    {/if}
  </div>
</div>

<div class="eliv-wf-studio-drawer-body">
  {#if groupedNodes.length === 0}
    <p class="eliv-wf-sub" style:padding="8px">No matching nodes.</p>
  {:else}
    {#each groupedNodes as group (group.category)}
      {@const isCollapsed = query.trim() === '' && collapsedCats.has(group.category)}
      <div class="eliv-wf-rail-group">
        <button
          type="button"
          class="eliv-wf-lib-cat"
          data-cat={group.category}
          aria-expanded={!isCollapsed}
          onclick={() => toggleCategory(group.category)}
        >
          <span class="eliv-wf-browser-cat-lead">
            <Icon name={isCollapsed ? 'chevron-right' : 'chevron-down'} />
            <span class="eliv-wf-browser-cat-bar"></span>
            <span>{group.category}</span>
          </span>
          <Badge value={group.nodes.length} />
        </button>

        {#if !isCollapsed}
          {#each group.nodes as desc (desc.kind)}
            <button
              type="button"
              class="eliv-wf-lib-node"
              draggable={!disabled}
              {disabled}
              title={disabled ? desc.description : `${desc.label}: ${desc.description} (drag onto canvas or click to add)`}
              ondragstart={(e) => onDragStart(e, desc)}
              onclick={() => onInsertNode(desc.kind)}
            >
              <span class="eliv-wf-tpl-copy">
                <span class="eliv-wf-run-title">{desc.label}</span>
                <span class="eliv-wf-lib-desc">{desc.description}</span>
              </span>
              <Icon name="plus" />
            </button>
          {/each}
        {/if}
      </div>
    {/each}
  {/if}
</div>
