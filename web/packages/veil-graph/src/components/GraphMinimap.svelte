<script lang="ts">
  import { computeMinimapFrame, estimatedNodeRect } from '../core/geometry';
  import type { GraphCanvasControl } from '../core/canvas-control.svelte';
  import type { GraphDocument } from '../core/types';

  const MAP_W = 176;
  const MAP_H = 112;

  let { doc, ctrl }: { doc: GraphDocument; ctrl: GraphCanvasControl } = $props();

  const frame = $derived(computeMinimapFrame(doc, ctrl.nodeSizes, ctrl.viewport, ctrl.stageWidth, ctrl.stageHeight, MAP_W, MAP_H));

  function jump(event: PointerEvent): void {
    const rect = (event.currentTarget as SVGSVGElement).getBoundingClientRect();
    ctrl.panToWorldCenter({
      x: (event.clientX - rect.left - frame.ox) / frame.scale,
      y: (event.clientY - rect.top - frame.oy) / frame.scale,
    });
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="vl-g-minimap" onpointerdown={(event) => event.stopPropagation()}>
  <svg class="vl-g-minimap-svg" viewBox={`0 0 ${String(MAP_W)} ${String(MAP_H)}`} onpointerdown={jump}>
    {#each doc.groups as group (group.id)}
      <rect
        class="vl-g-minimap-group"
        x={group.x * frame.scale + frame.ox}
        y={group.y * frame.scale + frame.oy}
        width={Math.max(4, group.width * frame.scale)}
        height={Math.max(4, group.height * frame.scale)}
      />
    {/each}
    {#each doc.nodes as node (node.id)}
      {@const r = estimatedNodeRect(node, ctrl.nodeSizes.get(node.id))}
      <rect
        class="vl-g-minimap-node"
        data-selected={ctrl.selectedNodes.has(node.id) ? '' : undefined}
        x={r.x * frame.scale + frame.ox}
        y={r.y * frame.scale + frame.oy}
        width={Math.max(5, r.width * frame.scale)}
        height={Math.max(4, r.height * frame.scale)}
      />
    {/each}
    <rect class="vl-g-minimap-vp" x={frame.vpX} y={frame.vpY} width={frame.vpW} height={frame.vpH} />
  </svg>
</div>
