<script lang="ts">
  import { Tag } from 'veil-ui';
  import type { GraphGroupModel } from '../core/types';
  import './graph-group.css';

  let {
    group,
    selected = false,
    readonly = false,
    onPointerDownHead,
    onContextMenu,
    onStartResize,
  }: {
    group: GraphGroupModel;
    selected?: boolean;
    readonly?: boolean;
    onPointerDownHead?: ((event: PointerEvent) => void) | undefined;
    onContextMenu?: ((event: MouseEvent) => void) | undefined;
    onStartResize?: ((event: PointerEvent) => void) | undefined;
  } = $props();
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="vl-g-group"
  data-tone={group.tone !== undefined && group.tone !== 'neutral' ? group.tone : undefined}
  data-state={group.state !== undefined && group.state !== 'normal' ? group.state : undefined}
  data-selected={selected ? '' : undefined}
  style:--vl-g-gx={`${String(group.x)}px`}
  style:--vl-g-gy={`${String(group.y)}px`}
  style:--vl-g-gw={`${String(group.width)}px`}
  style:--vl-g-gh={`${String(group.height)}px`}
  oncontextmenu={onContextMenu}
>
  <div class="vl-g-group-head" onpointerdown={onPointerDownHead}>
    <span class="vl-g-group-lead">
      <span class="vl-g-group-mark"></span>
      <span class="vl-g-group-title">{group.title}</span>
    </span>
    {#if group.state === 'bypass'}<Tag tone="accent">Bypass</Tag>{/if}
    {#if group.state === 'mute'}<Tag>Mute</Tag>{/if}
  </div>
  {#if !readonly && onStartResize !== undefined}
    <div
      class="vl-g-group-resize"
      title="Resize group"
      onpointerdown={(event) => {
        event.stopPropagation();
        onStartResize(event);
      }}
    ></div>
  {/if}
</div>
