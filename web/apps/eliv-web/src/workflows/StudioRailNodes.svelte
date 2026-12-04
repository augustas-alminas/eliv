<script lang="ts">
  import { Badge, Icon, Search } from 'veil-ui';
  import { useWorkbench, type NodeDescriptor } from '$core';

  const DRAG_MIME = 'application/x-eliv-node-kind';

  const store = useWorkbench();
  let query = $state('');
  let collapsedCats = $state<ReadonlySet<string>>(new Set());

  const groupedNodes = $derived.by(() => {
    const all = (store.workflows.catalog?.nodes ?? []).filter(
      (n) => n.kind !== 'subgraph.input' && n.kind !== 'subgraph.output',
    );
    const q = query.trim().toLowerCase();
    const groups = new Map<string, NodeDescriptor[]>();
    for (const desc of all) {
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

  function toggleCategory(cat: string): void {
    const next = new Set(collapsedCats);
    if (next.has(cat)) next.delete(cat);
    else next.add(cat);
    collapsedCats = next;
  }

  function onDragStart(event: DragEvent, desc: NodeDescriptor): void {
    if (event.dataTransfer === null) return;
    event.dataTransfer.setData(DRAG_MIME, desc.kind);
    event.dataTransfer.effectAllowed = 'copy';
  }
</script>

<div class="eliv-wf-rail-runs-head">
  <div class="eliv-wf-rail-label">
    <span>Node Library</span>
    <span class="eliv-wf-lib-desc">Drag or click</span>
  </div>
  <Search bind:value={query} label="Search nodes" placeholder="Search nodes…" />
</div>

<div class="eliv-wf-rail-runs">
  {#if groupedNodes.length === 0}
    <p class="eliv-wf-sub" style:padding="8px">No matching nodes.</p>
  {:else}
    {#each groupedNodes as group (group.category)}
      {@const isCollapsed = query.trim() === '' && collapsedCats.has(group.category)}
      <div class="eliv-wf-rail-group">
        <button type="button" class="eliv-wf-lib-cat" onclick={() => toggleCategory(group.category)}>
          <span class="eliv-wf-browser-cat-lead">
            <Icon name={isCollapsed ? 'chevron-right' : 'chevron-down'} />
            <span>{group.category}</span>
          </span>
          <Badge value={group.nodes.length} />
        </button>

        {#if !isCollapsed}
          {#each group.nodes as desc (desc.kind)}
            <button
              type="button"
              class="eliv-wf-lib-node"
              draggable="true"
              title={`${desc.label}: ${desc.description} (drag onto canvas or click to add)`}
              ondragstart={(e) => onDragStart(e, desc)}
              onclick={() => store.workflows.requestStudioInsertNode(desc.kind)}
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
