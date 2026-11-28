<script lang="ts">
  import { Button } from 'veil-ui';
  import {
    canPanImage,
    formatZoomPercent,
    IMAGE_PIXELATED_THRESHOLD,
    type ImageViewport,
    type Point2D,
    type Size2D,
  } from '$core';

  const KEY_PAN_STEP = 48;

  let {
    src,
    name,
    viewport,
    scale,
    isFit,
    isActual,
    isCentered,
    stageSize,
    dims,
    onDims,
    onStageResize,
    onWheelZoom,
    onPan,
    onDoubleClick,
    onZoomIn,
    onZoomOut,
    onCenter,
    onFit,
    onActual,
  }: {
    src: string;
    name: string;
    viewport: ImageViewport;
    scale: number;
    isFit: boolean;
    isActual: boolean;
    isCentered: boolean;
    stageSize: Size2D;
    dims: Size2D | null;
    onDims: (dims: Size2D) => void;
    onStageResize: (size: Size2D) => void;
    onWheelZoom: (deltaY: number, deltaMode: number, ctrlKey: boolean, pointerOffset: Point2D) => void;
    onPan: (dx: number, dy: number) => void;
    onDoubleClick: (pointerOffset: Point2D) => void;
    onZoomIn: () => void;
    onZoomOut: () => void;
    onCenter: () => void;
    onFit: () => void;
    onActual: () => void;
  } = $props();

  let stageEl = $state<HTMLDivElement | null>(null);
  let dragging = $state(false);
  let endDrag: (() => void) | null = null;

  // A drag still in flight when the image is swapped or closed ends with the component.
  $effect(() => () => endDrag?.());

  const pannable = $derived(canPanImage(scale, stageSize, dims));
  const pixelated = $derived(scale >= IMAGE_PIXELATED_THRESHOLD);

  function pointerOffsetFromCenter(event: { readonly clientX: number; readonly clientY: number }): Point2D {
    if (stageEl === null) return { x: 0, y: 0 };
    const rect = stageEl.getBoundingClientRect();
    return {
      x: event.clientX - rect.left - rect.width / 2,
      y: event.clientY - rect.top - rect.height / 2,
    };
  }

  function onLoad(event: Event): void {
    const img = event.currentTarget;
    if (!(img instanceof HTMLImageElement)) return;
    const w = img.naturalWidth > 0 ? img.naturalWidth : Math.max(1, Math.round(img.clientWidth || 512));
    const h = img.naturalHeight > 0 ? img.naturalHeight : Math.max(1, Math.round(img.clientHeight || 512));
    onDims({ w, h });
  }

  $effect(() => {
    const el = stageEl;
    if (el === null) return;
    const updateSize = (): void => {
      onStageResize({ w: el.clientWidth, h: el.clientHeight });
    };
    updateSize();
    const ro = new ResizeObserver(updateSize);
    ro.observe(el);

    const handleWheel = (event: WheelEvent): void => {
      event.preventDefault();
      onWheelZoom(event.deltaY, event.deltaMode, event.ctrlKey, pointerOffsetFromCenter(event));
    };
    el.addEventListener('wheel', handleWheel, { passive: false });

    return () => {
      ro.disconnect();
      el.removeEventListener('wheel', handleWheel);
    };
  });

  function handlePointerDown(event: PointerEvent): void {
    if (event.button !== 0 || stageEl === null) return;
    stageEl.focus({ preventScroll: true });
    if (!pannable) return;
    event.preventDefault();
    endDrag?.();

    // The stage captures the pointer, so the drag keeps its events past the pane edge; it follows that one
    // pointer only and ends exactly once: on release, cancel, a lost capture, the window losing focus or unmount.
    const target = stageEl;
    const pointerId = event.pointerId;
    let lastX = event.clientX;
    let lastY = event.clientY;
    dragging = true;
    try {
      target.setPointerCapture(pointerId);
    } catch {
      // Pointer already released; the next press or a window blur ends this drag.
    }

    const onMove = (move: PointerEvent): void => {
      if (move.pointerId !== pointerId) return;
      const dx = move.clientX - lastX;
      const dy = move.clientY - lastY;
      lastX = move.clientX;
      lastY = move.clientY;
      if (dx !== 0 || dy !== 0) onPan(dx, dy);
    };
    const onRelease = (up: PointerEvent): void => {
      if (up.pointerId === pointerId) finish();
    };
    const finish = (): void => {
      if (endDrag !== finish) return;
      endDrag = null;
      dragging = false;
      target.removeEventListener('pointermove', onMove);
      for (const type of ['pointerup', 'pointercancel', 'lostpointercapture'] as const) {
        target.removeEventListener(type, onRelease);
      }
      globalThis.removeEventListener('blur', finish);
      if (target.hasPointerCapture(pointerId)) target.releasePointerCapture(pointerId);
    };
    endDrag = finish;
    target.addEventListener('pointermove', onMove);
    for (const type of ['pointerup', 'pointercancel', 'lostpointercapture'] as const) {
      target.addEventListener(type, onRelease);
    }
    globalThis.addEventListener('blur', finish);
  }

  function handleDoubleClick(event: MouseEvent): void {
    event.preventDefault();
    onDoubleClick(pointerOffsetFromCenter(event));
  }

  function handleKeyDown(event: KeyboardEvent): void {
    // Leave browser and app chords alone (Ctrl+C, Ctrl+0, Ctrl+= …).
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    if (event.key === '+' || event.key === '=') {
      event.preventDefault();
      onZoomIn();
    } else if (event.key === '-') {
      event.preventDefault();
      onZoomOut();
    } else if (event.key === '0') {
      event.preventDefault();
      onFit();
    } else if (event.key === '1') {
      event.preventDefault();
      onActual();
    } else if (event.key === 'c' || event.key === 'C') {
      event.preventDefault();
      onCenter();
    } else if (event.key === 'ArrowLeft') {
      event.preventDefault();
      onPan(KEY_PAN_STEP, 0);
    } else if (event.key === 'ArrowRight') {
      event.preventDefault();
      onPan(-KEY_PAN_STEP, 0);
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      onPan(0, KEY_PAN_STEP);
    } else if (event.key === 'ArrowDown') {
      event.preventDefault();
      onPan(0, -KEY_PAN_STEP);
    }
  }
</script>

<div class="eliv-pv-img-wrap">
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <div
    class="eliv-pv-img-stage"
    role="application"
    aria-label={`Image preview: ${name}`}
    tabindex="0"
    data-pannable={pannable ? '' : undefined}
    data-dragging={dragging ? '' : undefined}
    bind:this={stageEl}
    onpointerdown={handlePointerDown}
    ondblclick={handleDoubleClick}
    onkeydown={handleKeyDown}
  >
    <div
      class="eliv-pv-img-canvas"
      data-sized={dims !== null ? '' : undefined}
      data-pixelated={pixelated ? '' : undefined}
      style:width={dims === null ? undefined : `${String(dims.w)}px`}
      style:height={dims === null ? undefined : `${String(dims.h)}px`}
      style:transform={`translate3d(${String(viewport.tx)}px, ${String(viewport.ty)}px, 0) scale(${String(scale)})`}
    >
      <img class="eliv-pv-img" {src} alt={name} draggable="false" onload={onLoad} />
    </div>
  </div>

  <div class="eliv-pv-img-hud" role="toolbar" aria-label="Image zoom controls">
    <Button variant="ghost" size="sm" icon="minus" label="Zoom out" onclick={onZoomOut} />
    <span class="eliv-pv-zoom-pct" title="Zoom level">{formatZoomPercent(scale)}</span>
    <Button variant="ghost" size="sm" icon="plus" label="Zoom in" onclick={onZoomIn} />
    <span class="eliv-pv-hud-sep" aria-hidden="true"></span>
    <Button variant="ghost" size="sm" disabled={isCentered} onclick={onCenter}>Center</Button>
    <Button variant={isFit ? 'secondary' : 'ghost'} size="sm" onclick={onFit}>Fit</Button>
    <Button variant={isActual ? 'secondary' : 'ghost'} size="sm" onclick={onActual}>100%</Button>
  </div>
</div>
