/* oxlint-disable prefer-readonly-parameter-types -- attaches PointerEvent listeners on globalThis */
import {
  computeWorkbenchLayout,
  PREVIEW_DEFAULT,
  PREVIEW_MIN,
  PREVIEW_RATIO_MAX,
  PREVIEW_RATIO_MIN,
  RAIL_DEFAULT,
  RAIL_MAX,
  RAIL_MIN,
  SESSION_DEFAULT,
  SESSION_MAX,
  SESSION_MIN,
  TERMINAL_DOCK_MIN,
  TERMINAL_EXPANDED_MIN,
  type SheetPaneId,
  type WorkbenchLayoutInput,
  type WorkbenchLayoutResult,
} from './workbench-layout';

export function previewMaxWidth(): number {
  return Math.max(PREVIEW_MIN, Math.floor(globalThis.innerWidth * 0.78));
}

export interface WorkbenchWidthsInput {
  readonly viewport: number;
  readonly railOpen: boolean;
  readonly railWidth: number;
  readonly previewOpen: boolean;
  readonly previewWidth: number;
  readonly previewWide: boolean;
  readonly sessionOpen?: boolean;
  readonly sessionWidth?: number;
}

export interface WorkbenchWidthsResult {
  readonly left: number;
  readonly right: number;
  readonly session: number;
}

/** Backwards-compatible wrapper returning docked widths from `computeWorkbenchLayout`. */
export function computeWorkbenchWidths(opts: WorkbenchWidthsInput): WorkbenchWidthsResult {
  const res = computeWorkbenchLayout({
    viewport: opts.viewport,
    railOpen: opts.railOpen,
    railWidth: opts.railWidth,
    railCustomized: true,
    previewOpen: opts.previewOpen,
    previewWidth: opts.previewWidth,
    previewWide: opts.previewWide,
    sessionOpen: opts.sessionOpen === true,
    sessionWidth: opts.sessionWidth ?? SESSION_DEFAULT,
    sessionCustomized: opts.sessionWidth !== undefined,
  });
  return { left: res.left, right: res.right, session: res.session };
}

export function hasStoredKey(key: string): boolean {
  try {
    return globalThis.localStorage.getItem(key) !== null;
  } catch {
    return false;
  }
}

export function readStoredNumber(key: string, fallback: number, min: number, max: number): number {
  try {
    const raw = globalThis.localStorage.getItem(key);
    const parsed = raw === null ? Number.NaN : Number(raw);
    if (Number.isFinite(parsed)) return Math.min(max, Math.max(min, Math.round(parsed)));
  } catch {
    // Storage unavailable.
  }
  return fallback;
}

export function readStoredFloat(key: string, min: number, max: number): number | null {
  try {
    const raw = globalThis.localStorage.getItem(key);
    const parsed = raw === null ? Number.NaN : Number(raw);
    if (Number.isFinite(parsed)) return Math.min(max, Math.max(min, parsed));
  } catch {
    // Storage unavailable.
  }
  return null;
}

export function readStoredBool(key: string, fallback: boolean): boolean {
  try {
    const raw = globalThis.localStorage.getItem(key);
    if (raw === 'true') return true;
    if (raw === 'false') return false;
  } catch {
    // Storage unavailable.
  }
  return fallback;
}

export function readStoredString(key: string, fallback: string): string {
  try {
    const raw = globalThis.localStorage.getItem(key);
    if (raw !== null && raw !== '') return raw;
  } catch {
    // Storage unavailable.
  }
  return fallback;
}

export function writeStored(key: string, value: string): void {
  try {
    globalThis.localStorage.setItem(key, value);
  } catch {
    // Storage unavailable.
  }
}

/** The press that starts a width drag: where it began, which pointer, and the handle it landed on. */
export interface DragStart {
  readonly clientX: number;
  readonly pointerId: number;
  readonly currentTarget: EventTarget | null;
}

interface CapturingTarget extends EventTarget {
  setPointerCapture?: (pointerId: number) => void;
  releasePointerCapture?: (pointerId: number) => void;
  hasPointerCapture?: (pointerId: number) => boolean;
}

/**
 * Follows a pane-width drag until it ends, however it ends. The handle captures the pointer, so the drag keeps its
 * events past the window edge and over iframes; it ends exactly once, on pointerup, pointercancel, a lost capture or
 * the window losing focus, so a release the page never saw cannot leave the pane following the mouse.
 */
export function startDragWidth(
  start: DragStart,
  startWidth: number,
  direction: 1 | -1,
  bounds: { readonly min: number; readonly max: number },
  onUpdate: (next: number) => void,
  storageKey: string,
  onDone?: (finalWidth: number) => void,
  win: EventTarget = globalThis,
): void {
  const handle: CapturingTarget | null = start.currentTarget;
  const id = start.pointerId;
  let latest = startWidth;
  let done = false;
  try {
    handle?.setPointerCapture?.(id);
  } catch {
    // The pointer is already gone; the window listeners still end the drag.
  }
  const onMove = (move: Event): void => {
    if (!('clientX' in move) || typeof move.clientX !== 'number') return;
    const delta = (move.clientX - start.clientX) * direction;
    latest = Math.min(bounds.max, Math.max(bounds.min, Math.round(startWidth + delta)));
    onUpdate(latest);
  };
  const finish = (): void => {
    if (done) return;
    done = true;
    win.removeEventListener('pointermove', onMove);
    for (const type of ['pointerup', 'pointercancel', 'blur']) win.removeEventListener(type, finish);
    handle?.removeEventListener('lostpointercapture', finish);
    if (handle?.hasPointerCapture?.(id) === true) handle.releasePointerCapture?.(id);
    writeStored(storageKey, String(latest));
    onDone?.(latest);
  };
  win.addEventListener('pointermove', onMove);
  for (const type of ['pointerup', 'pointercancel', 'blur']) win.addEventListener(type, finish);
  handle?.addEventListener('lostpointercapture', finish);
}

export interface ResizableWorkbenchTarget {
  readonly view: string;
  readonly selectedSessionId: string | null;
  readonly railCollapsed: boolean;
  railWidth: number;
  railCustomized: boolean;
  readonly previewOpen: boolean;
  readonly previewWidth: number;
  readonly previewIsWide: boolean;
  defaultPreviewWidth: number;
  previewRatio: number | null;
  readonly sessionSidebarOpen: boolean;
  sessionWidth: number;
  sessionCustomized: boolean;
  resizing: boolean;
  setPreviewDragWidth: (sessionId: string, width: number) => void;
  commitSessionUi: () => void;
}

function liveLayoutInput(target: ResizableWorkbenchTarget): WorkbenchLayoutInput {
  const inTerminal = target.view === 'terminal';
  return {
    viewport: globalThis.innerWidth,
    railOpen: !target.railCollapsed,
    railWidth: target.railWidth,
    railCustomized: target.railCustomized,
    previewOpen: inTerminal && target.previewOpen,
    previewWidth: target.previewWidth,
    previewRatio: target.previewRatio,
    previewWide: target.previewIsWide,
    sessionOpen: inTerminal && target.sessionSidebarOpen,
    sessionWidth: target.sessionWidth,
    sessionCustomized: target.sessionCustomized,
  };
}

export function dragRailPane(event: PointerEvent, target: ResizableWorkbenchTarget): void {
  if (event.button !== 0) return;
  event.preventDefault();
  target.resizing = true;
  const live = computeWorkbenchLayout(liveLayoutInput(target));
  const startWidth = live.left > 0 ? live.left : target.railWidth;
  const reservedPreview = live.previewMode === 'dock' ? PREVIEW_MIN : 0;
  const reservedSession = live.sessionMode === 'dock' ? SESSION_MIN : 0;
  const maxWidth = Math.min(
    RAIL_MAX,
    Math.max(RAIL_MIN, globalThis.innerWidth - TERMINAL_DOCK_MIN - reservedPreview - reservedSession),
  );
  startDragWidth(
    event,
    startWidth,
    1,
    { min: RAIL_MIN, max: maxWidth },
    (w) => {
      target.railCustomized = true;
      target.railWidth = w;
    },
    'eliv.railWidth',
    () => {
      target.resizing = false;
    },
  );
}

export function dragPreviewPane(event: PointerEvent, target: ResizableWorkbenchTarget): void {
  const sid = target.selectedSessionId;
  if (sid === null || event.button !== 0) return;
  event.preventDefault();
  target.resizing = true;
  // Pass live `previewWide: target.previewIsWide` so dragging after Expand (<) starts at the exact rendered width (0px offset).
  const live = computeWorkbenchLayout(liveLayoutInput(target));
  const remaining = Math.max(PREVIEW_MIN, globalThis.innerWidth - live.left - live.session);
  const dragMax = Math.max(PREVIEW_MIN, Math.min(previewMaxWidth(), remaining - TERMINAL_EXPANDED_MIN));
  const startWidth = live.right > 0 ? live.right : target.previewWidth;
  startDragWidth(
    event,
    startWidth,
    -1,
    { min: PREVIEW_MIN, max: dragMax },
    (w) => {
      target.defaultPreviewWidth = w;
      target.previewRatio = Math.min(PREVIEW_RATIO_MAX, Math.max(PREVIEW_RATIO_MIN, w / remaining));
      target.setPreviewDragWidth(sid, w);
    },
    'eliv.previewWidth',
    (finalW) => {
      const ratio = Math.min(PREVIEW_RATIO_MAX, Math.max(PREVIEW_RATIO_MIN, finalW / remaining));
      target.previewRatio = ratio;
      writeStored('eliv.previewRatio', ratio.toFixed(4));
      target.resizing = false;
      target.commitSessionUi();
    },
  );
}

export function dragSessionPane(event: PointerEvent, target: ResizableWorkbenchTarget): void {
  if (event.button !== 0) return;
  event.preventDefault();
  target.resizing = true;
  const live = computeWorkbenchLayout(liveLayoutInput(target));
  const startWidth = live.session > 0 ? live.session : target.sessionWidth;
  const reservedPreview = live.previewMode === 'dock' ? PREVIEW_MIN : 0;
  const maxWidth = Math.min(
    SESSION_MAX,
    Math.max(SESSION_MIN, globalThis.innerWidth - TERMINAL_DOCK_MIN - live.left - reservedPreview),
  );
  startDragWidth(
    event,
    startWidth,
    -1,
    { min: SESSION_MIN, max: maxWidth },
    (w) => {
      target.sessionCustomized = true;
      target.sessionWidth = w;
    },
    'eliv.sessionWidth',
    () => {
      target.resizing = false;
    },
  );
}

export interface SheetToggleTarget extends ResizableWorkbenchTarget {
  viewportWidth: number;
  railCollapsed: boolean;
  sessionSidebarOpen: boolean;
  activeSheet: SheetPaneId | null;
  readonly workbenchLayout: WorkbenchLayoutResult;
  patchActiveSession: (patch: { readonly previewOpen?: boolean }) => void;
}

export function syncViewportWidth(target: SheetToggleTarget, width: number): void {
  target.viewportWidth = width;
  const wb = target.workbenchLayout;
  if (
    (target.activeSheet === 'rail' && wb.railMode === 'dock') ||
    (target.activeSheet === 'preview' && wb.previewMode === 'dock') ||
    (target.activeSheet === 'session' && wb.sessionMode === 'dock')
  ) {
    target.activeSheet = null;
  }
}

export function toggleRailPane(target: SheetToggleTarget): void {
  if (!target.workbenchLayout.railCanDock) {
    target.activeSheet = target.activeSheet === 'rail' ? null : 'rail';
    return;
  }
  target.railCollapsed = !target.railCollapsed;
  if (target.activeSheet === 'rail') target.activeSheet = null;
  writeStored('eliv.railCollapsed', String(target.railCollapsed));
}

export function toggleSessionPane(target: SheetToggleTarget): void {
  if (!target.workbenchLayout.sessionCanDock) {
    if (target.workbenchLayout.sessionMode === 'sheet') {
      target.activeSheet = null;
    } else {
      target.sessionSidebarOpen = true;
      target.activeSheet = 'session';
    }
    return;
  }
  target.sessionSidebarOpen = !target.sessionSidebarOpen;
  if (target.activeSheet === 'session') target.activeSheet = null;
  writeStored('eliv.sessionSidebarOpen', String(target.sessionSidebarOpen));
}

export function togglePreviewPane(target: SheetToggleTarget): void {
  if (!target.workbenchLayout.previewCanDock) {
    if (target.workbenchLayout.previewMode === 'sheet') {
      target.activeSheet = null;
    } else {
      target.patchActiveSession({ previewOpen: true });
      target.activeSheet = 'preview';
    }
    return;
  }
  target.patchActiveSession({ previewOpen: !target.previewOpen });
  if (target.activeSheet === 'preview') target.activeSheet = null;
}

export { PREVIEW_DEFAULT, PREVIEW_MIN, RAIL_DEFAULT, RAIL_MAX, RAIL_MIN, SESSION_DEFAULT, SESSION_MAX, SESSION_MIN };
