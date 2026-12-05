<script lang="ts">
  import { Button } from 'veil-ui';
  import type { GraphCanvasControl } from '../core/canvas-control.svelte';
  import type { GraphDocument } from '../core/types';
  import GraphMinimap from './GraphMinimap.svelte';
  import './graph-hud.css';

  let {
    doc,
    ctrl,
    readonly = false,
  }: {
    doc: GraphDocument;
    ctrl: GraphCanvasControl;
    readonly?: boolean;
  } = $props();
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="vl-g-hud" onpointerdown={(event) => event.stopPropagation()}>
  {#if ctrl.showMinimap}
    <GraphMinimap {doc} {ctrl} />
  {/if}
  <div class="vl-g-hud-bar" role="toolbar" aria-label="Canvas controls">
    <Button variant="ghost" size="sm" onclick={() => ctrl.fitToStage(doc)} label="Fit graph (F)">Fit</Button>
    <span class="vl-g-hud-sep" aria-hidden="true"></span>
    <Button variant="ghost" size="sm" icon="minus" label="Zoom out" onclick={() => ctrl.zoomStep(0.85)} />
    <Button variant="ghost" size="sm" label="Reset zoom" onclick={() => ctrl.resetZoom()}>
      {String(Math.round(ctrl.viewport.zoom * 100))}%
    </Button>
    <Button variant="ghost" size="sm" icon="plus" label="Zoom in" onclick={() => ctrl.zoomStep(1.18)} />
    <span class="vl-g-hud-sep" aria-hidden="true"></span>
    {#if !readonly}
      <Button
        variant={ctrl.snapToGrid ? 'secondary' : 'ghost'}
        size="sm"
        label="Toggle grid snap"
        onclick={() => (ctrl.snapToGrid = !ctrl.snapToGrid)}
      >Snap</Button>
    {/if}
    <Button
      variant={ctrl.showWires ? 'ghost' : 'secondary'}
      size="sm"
      icon="eye"
      label={ctrl.showWires ? 'Dim wires' : 'Show wires'}
      onclick={() => (ctrl.showWires = !ctrl.showWires)}
    />
    <Button
      variant={ctrl.showMinimap ? 'secondary' : 'ghost'}
      size="sm"
      icon="layers"
      label="Toggle minimap (M)"
      onclick={() => (ctrl.showMinimap = !ctrl.showMinimap)}
    />
  </div>
</div>
