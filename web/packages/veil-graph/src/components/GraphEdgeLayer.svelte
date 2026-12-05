<script lang="ts">
  import { cubicBezierMidpoint, cubicBezierMidpointAngle, cubicBezierPath } from '../core/geometry';
  import { toneDotVar, type GraphWireDraft } from '../core/types';
  import type { RenderedEdge } from '../core/wire-math';
  import './graph-edge.css';

  let {
    edges,
    wireDraft = null,
    readonly = false,
    onHoverEdge,
    onSelectEdge,
    onContextMenuEdge,
  }: {
    edges: readonly RenderedEdge[];
    wireDraft?: GraphWireDraft | null;
    readonly?: boolean;
    onHoverEdge?: ((edgeId: string | null) => void) | undefined;
    onSelectEdge?: ((edgeId: string) => void) | undefined;
    onContextMenuEdge?: ((edgeId: string, event: MouseEvent) => void) | undefined;
  } = $props();

  const wireEnd = $derived(wireDraft?.snapTarget?.worldPos ?? wireDraft?.cursorWorld ?? null);
</script>

<svg class="vl-g-edges" aria-hidden="true">
  {#each edges as item (item.edge.id)}
    {@const stroke = item.selected
      ? 'var(--vl-accent-edge)'
      : item.connSelected && !readonly
        ? 'var(--vl-ink)'
        : item.color}
    <g data-dimmed={item.edge.dimmed === true ? '' : undefined}>
      <path class="vl-g-edge-casing" data-selected={item.connSelected || item.selected ? '' : undefined} d={item.path} />
      <path
        class="vl-g-edge-path"
        data-kind={item.edge.kind}
        data-active={item.edge.active === true || item.selected || item.hovered ? '' : undefined}
        d={item.path}
        {stroke}
      />
      {#if item.edge.pulsing === true}
        <path class="vl-g-edge-pulse" d={item.path} />
      {/if}
      {#if item.edge.kind === 'flow'}
        <polygon
          class="vl-g-edge-arrow"
          points="-5.5,-4 6,0 -5.5,4 -2.5,0"
          transform={`translate(${String(item.mid.x)} ${String(item.mid.y)}) rotate(${String(item.angle)})`}
          fill={stroke}
        />
      {:else}
        <circle class="vl-g-edge-mid" cx={item.mid.x} cy={item.mid.y} r={item.hovered || item.selected ? 3.5 : 2.4} fill={stroke} />
      {/if}
      <path
        class="vl-g-edge-hit"
        role="button"
        tabindex="-1"
        aria-label={`Select wire from ${item.edge.from} to ${item.edge.to}`}
        d={item.path}
        onpointerenter={() => onHoverEdge?.(item.edge.id)}
        onpointerleave={() => onHoverEdge?.(null)}
        onpointerdown={(event) => {
          event.stopPropagation();
          onSelectEdge?.(item.edge.id);
        }}
        oncontextmenu={(event) => onContextMenuEdge?.(item.edge.id, event)}
      />
    </g>
  {/each}

  {#if wireDraft !== null && wireEnd !== null}
    {@const fromPt = wireDraft.side === 'from_output' ? wireDraft.startWorld : wireEnd}
    {@const toPt = wireDraft.side === 'from_output' ? wireEnd : wireDraft.startWorld}
    {@const stroke = wireDraft.snapTarget !== null ? 'var(--vl-ok-dot)' : toneDotVar(wireDraft.tone)}
    {@const mid = cubicBezierMidpoint(fromPt, toPt)}
    {@const angle = cubicBezierMidpointAngle(fromPt, toPt)}
    <path
      class="vl-g-edge-draft"
      data-kind={wireDraft.kind}
      data-snapped={wireDraft.snapTarget !== null ? '' : undefined}
      d={cubicBezierPath(fromPt, toPt)}
      {stroke}
    />
    {#if wireDraft.kind === 'flow'}
      <polygon
        class="vl-g-edge-arrow"
        points="-5.5,-4 6,0 -5.5,4 -2.5,0"
        transform={`translate(${String(mid.x)} ${String(mid.y)}) rotate(${String(angle)})`}
        fill={stroke}
      />
    {/if}
  {/if}
</svg>
