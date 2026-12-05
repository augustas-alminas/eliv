<script lang="ts">
  import type { Snippet } from 'svelte';
  import { Button, Popover } from 'veil-ui';
  import { estimatedNodeRect } from '../core/geometry';
  import type { GraphCanvasControl } from '../core/canvas-control.svelte';
  import { GRAPH_TONES, toneDotVar, type GraphDocument, type GraphNodeState, type GraphTone } from '../core/types';
  import './graph-selection-bar.css';

  let {
    doc,
    ctrl,
    onSetTone,
    onSetState,
    onTogglePin,
    onDelete,
    extra,
  }: {
    doc: GraphDocument;
    ctrl: GraphCanvasControl;
    onSetTone?: ((tone: GraphTone) => void) | undefined;
    onSetState?: ((state: GraphNodeState) => void) | undefined;
    onTogglePin?: (() => void) | undefined;
    onDelete?: (() => void) | undefined;
    extra?: Snippet | undefined;
  } = $props();

  const barPos = $derived.by(() => {
    const items = [
      ...doc.nodes.filter((n) => ctrl.selectedNodes.has(n.id)).map((n) => estimatedNodeRect(n, ctrl.nodeSizes.get(n.id))),
      ...doc.groups.filter((g) => ctrl.selectedGroups.has(g.id)),
    ];
    if (items.length === 0) return null;
    const minX = Math.min(...items.map((r) => r.x));
    const maxX = Math.max(...items.map((r) => r.x + r.width));
    const minY = Math.min(...items.map((r) => r.y));
    const left = Math.max(84, Math.min(ctrl.stageWidth - 84, ctrl.viewport.panX + ((minX + maxX) / 2) * ctrl.viewport.zoom));
    const top = Math.max(48, ctrl.viewport.panY + minY * ctrl.viewport.zoom - 10);
    return { left, top };
  });

  const primary = $derived(
    doc.nodes.find((n) => ctrl.selectedNodes.has(n.id)) ?? doc.groups.find((g) => ctrl.selectedGroups.has(g.id)) ?? null,
  );
</script>

{#if barPos !== null && primary !== null}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="vl-g-selbar"
    role="toolbar"
    tabindex="-1"
    aria-label="Selection actions"
    style:--vl-g-sel-x={`${String(barPos.left)}px`}
    style:--vl-g-sel-y={`${String(barPos.top)}px`}
    onpointerdown={(event) => event.stopPropagation()}
  >
    {#if onSetTone !== undefined}
      <Popover label="Node tone" icon="tag" words={false} variant="ghost" size="sm">
        {#snippet children(close)}
          <div class="vl-g-swatches" role="radiogroup" aria-label="Choose tone">
            {#each GRAPH_TONES as tone (tone)}
              <button
                type="button"
                class="vl-g-swatch"
                data-active={(primary.tone ?? 'neutral') === tone ? '' : undefined}
                style:--vl-g-swatch-dot={toneDotVar(tone)}
                aria-label={`Tone: ${tone}`}
                title={tone}
                onclick={() => {
                  onSetTone(tone);
                  close();
                }}
              ></button>
            {/each}
          </div>
        {/snippet}
      </Popover>
    {/if}
    {#if onSetState !== undefined}
      <Button
        variant={primary.state === 'bypass' ? 'secondary' : 'ghost'}
        size="sm"
        onclick={() => onSetState(primary.state === 'bypass' ? 'normal' : 'bypass')}
      >Bypass</Button>
      <Button
        variant={primary.state === 'mute' ? 'secondary' : 'ghost'}
        size="sm"
        onclick={() => onSetState(primary.state === 'mute' ? 'normal' : 'mute')}
      >Mute</Button>
    {/if}
    {#if onTogglePin !== undefined && ctrl.selectedNodes.size > 0}
      <Button variant="ghost" size="sm" icon="pin" label="Pin position" onclick={onTogglePin} />
    {/if}
    {#if extra !== undefined}{@render extra()}{/if}
    {#if onDelete !== undefined}
      <Button variant="danger" size="sm" icon="trash" label="Delete selection" onclick={onDelete} />
    {/if}
  </div>
{/if}
