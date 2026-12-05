/* oxlint-disable prefer-readonly-parameter-types -- DOM event & resize observer wiring for GraphCanvas */
import { screenToWorld } from './geometry';
import type { GraphCanvasControl, GraphInteractionCallbacks } from './canvas-control.svelte';
import type { GraphDocument, GraphPoint } from './types';

export interface StageActions {
  readonly doc: () => GraphDocument;
  readonly readonly: () => boolean;
  readonly onDeleteSelection?: (() => void) | undefined;
  readonly onUndo?: (() => void) | undefined;
  readonly onRedo?: (() => void) | undefined;
  readonly onDuplicate?: (() => void) | undefined;
  readonly onDoubleClickEmpty?: ((worldPos: GraphPoint, screenPos: GraphPoint) => void) | undefined;
}

export function attachCanvasObservers(el: HTMLElement, ctrl: GraphCanvasControl): () => void {
  const onWheel = (event: WheelEvent): void => {
    ctrl.onWheel(event, el.getBoundingClientRect());
  };
  const onBlur = (): void => {
    ctrl.cancelInteractions();
  };
  el.addEventListener('wheel', onWheel, { passive: false });
  globalThis.addEventListener('blur', onBlur);
  const ro = new ResizeObserver(() => {
    ctrl.stageWidth = el.clientWidth;
    ctrl.stageHeight = el.clientHeight;
    ctrl.measureLayout(el);
  });
  ro.observe(el);
  return () => {
    el.removeEventListener('wheel', onWheel);
    globalThis.removeEventListener('blur', onBlur);
    ro.disconnect();
  };
}

export function isEditableTarget(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement || target instanceof HTMLSelectElement
  );
}

export function handleStageKeyDown(event: KeyboardEvent, ctrl: GraphCanvasControl, actions: StageActions): void {
  if (isEditableTarget(event.target)) return;
  if (event.code === 'Space' && !event.repeat) {
    event.preventDefault();
    ctrl.spacePanHeld = true;
    return;
  }
  const mod = event.ctrlKey || event.metaKey;
  const k = event.key.toLowerCase();
  if (k === 'f' && !mod) {
    ctrl.fitToStage(actions.doc());
  } else if (k === 'm' && !mod) {
    ctrl.showMinimap = !ctrl.showMinimap;
  } else if (actions.readonly()) {
    // Read-only graphs ignore edit shortcuts.
  } else if (event.key === 'Delete' || event.key === 'Backspace') {
    event.preventDefault();
    actions.onDeleteSelection?.();
  } else if (mod && k === 'z' && !event.shiftKey) {
    event.preventDefault();
    actions.onUndo?.();
  } else if ((mod && k === 'y') || (mod && event.shiftKey && k === 'z')) {
    event.preventDefault();
    actions.onRedo?.();
  } else if (mod && k === 'd') {
    event.preventDefault();
    actions.onDuplicate?.();
  } else if (event.key === 'F2' && ctrl.primaryNodeId !== null) {
    ctrl.renamingNodeId = ctrl.primaryNodeId;
  }
}

export function handleStagePointerDown(
  event: PointerEvent,
  hostEl: HTMLElement | null,
  ctrl: GraphCanvasControl,
  readonly: boolean,
): void {
  if (hostEl === null) return;
  captureHostPointer(hostEl, event.pointerId);
  if (event.button === 1 || (event.button === 0 && (event.altKey || ctrl.spacePanHeld))) {
    ctrl.startPan(event);
  } else if (event.button === 0) {
    if (event.shiftKey && !readonly) {
      ctrl.startMarquee(event, hostEl.getBoundingClientRect());
    } else {
      ctrl.clearSelection();
      ctrl.startPan(event);
    }
  }
}

export function handleStageDoubleClick(
  event: MouseEvent,
  hostEl: HTMLElement | null,
  ctrl: GraphCanvasControl,
  actions: StageActions,
): void {
  if (actions.readonly() || hostEl === null || ctrl.spacePanHeld) return;
  if (!ctrl.consumeStationaryDoubleClick()) return;
  const target = event.target instanceof Element ? event.target : null;
  if (target?.closest('.vl-g-node, .vl-g-group, .vl-g-selbar, .vl-g-hud') !== null) return;
  const rect = hostEl.getBoundingClientRect();
  const world = screenToWorld({ x: event.clientX - rect.left, y: event.clientY - rect.top }, ctrl.viewport);
  actions.onDoubleClickEmpty?.(world, { x: event.clientX, y: event.clientY });
}

export function captureHostPointer(hostEl: HTMLElement | null, pointerId: number): void {
  try {
    hostEl?.setPointerCapture(pointerId);
  } catch {
    // Synthetic events have no active pointer.
  }
}

export function releaseHostPointer(hostEl: HTMLElement | null, pointerId: number): void {
  try {
    if (hostEl?.hasPointerCapture(pointerId) === true) hostEl.releasePointerCapture(pointerId);
  } catch {
    // Ignore already released pointers.
  }
}

export function scheduleAutoFit(
  hostEl: HTMLElement | null,
  doc: GraphDocument,
  ctrl: GraphCanvasControl,
  onRun: () => void,
): (() => void) | undefined {
  if (hostEl === null || doc.nodes.length === 0) return undefined;
  onRun();
  const raf = requestAnimationFrame(() => {
    ctrl.measureLayout(hostEl);
    ctrl.fitToStage(doc);
  });
  return () => {
    cancelAnimationFrame(raf);
  };
}

export function structureSignature(doc: GraphDocument): string {
  const nPart = doc.nodes
    .map(
      (n) =>
        `${n.id}:${n.collapsed === true ? '1' : '0'}:${String(n.width ?? 0)}:${String(n.inputs.length)}:${String(n.outputs.length)}`,
    )
    .join('|');
  const ePart = doc.edges.map((e) => `${e.from}:${e.fromPort}->${e.to}:${e.toPort}`).join('|');
  return `${nPart}||${ePart}`;
}

export type { GraphInteractionCallbacks };
