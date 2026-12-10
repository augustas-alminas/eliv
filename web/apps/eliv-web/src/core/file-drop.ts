/* oxlint-disable prefer-readonly-parameter-types -- interacts with live DOM EventTarget and element hit-testing */

/** CustomEvent name emitted by `eliv-desktop` for native OS file drag-and-drop. */
export const DESKTOP_FILE_DROP_EVENT = 'eliv:file-drop';

export type DesktopFileDropEvent =
  | {
      readonly kind: 'enter';
      readonly paths: readonly string[];
      readonly x: number;
      readonly y: number;
      readonly scaleFactor: number;
    }
  | {
      readonly kind: 'over';
      readonly x: number;
      readonly y: number;
      readonly scaleFactor: number;
    }
  | {
      readonly kind: 'drop';
      readonly paths: readonly string[];
      readonly x: number;
      readonly y: number;
      readonly scaleFactor: number;
    }
  | { readonly kind: 'leave' };

export interface DropPoint {
  readonly x: number;
  readonly y: number;
}

export interface DropRect {
  readonly left: number;
  readonly top: number;
  readonly right: number;
  readonly bottom: number;
}

export interface DropTargetSurface {
  getBoundingClientRect(): DropRect;
  contains(node: unknown): boolean;
}

export interface TerminalFileDropOptions {
  readonly getDevicePixelRatio?: () => number;
  readonly elementFromPoint?: (x: number, y: number) => unknown;
}

const WINDOWS_QUOTE_CHARS = /[\s"'&|<>()^%!;$`{}[\],#]/u;
const POSIX_QUOTE_CHARS = /[\s"'\\&|<>()!;$*?{}[\]#`]/u;
const WINDOWS_DRIVE_ROOT = /^[A-Za-z]:\\$/u;
const WINDOWS_PATH_PREFIX = /^(?:[A-Za-z]:[\\/]|\\\\)/u;

function isRecord(value: unknown): value is Readonly<Record<string, unknown>> {
  return typeof value === 'object' && value !== null;
}

function parseFiniteNumber(value: unknown): number | null {
  return typeof value === 'number' && Number.isFinite(value) ? value : null;
}

function parseStringArray(value: unknown): readonly string[] | null {
  if (!Array.isArray(value)) return null;
  const out: string[] = [];
  for (const item of value) {
    if (typeof item !== 'string') return null;
    if (item.length > 0) out.push(item);
  }
  return out;
}

/** Validates an `eliv:file-drop` CustomEvent detail payload emitted by `eliv-desktop`. */
export function parseDesktopFileDropEvent(detail: unknown): DesktopFileDropEvent | null {
  if (!isRecord(detail) || typeof detail['kind'] !== 'string') return null;
  const kind = detail['kind'];
  if (kind === 'leave') return { kind: 'leave' };
  const x = parseFiniteNumber(detail['x']);
  const y = parseFiniteNumber(detail['y']);
  const rawScale = parseFiniteNumber(detail['scaleFactor']);
  if (x === null || y === null || rawScale === null || rawScale <= 0) return null;
  if (kind === 'over') return { kind: 'over', x, y, scaleFactor: rawScale };
  if (kind === 'enter' || kind === 'drop') {
    const paths = parseStringArray(detail['paths']);
    if (paths === null || paths.length === 0) return null;
    return { kind, paths, x, y, scaleFactor: rawScale };
  }
  return null;
}

/** Converts physical webview drag coordinates to CSS viewport coordinates (accounting for DPI and zoom). */
export function toClientPoint(x: number, y: number, scaleFactor: number, devicePixelRatio?: number): DropPoint {
  const dpr =
    devicePixelRatio !== undefined && Number.isFinite(devicePixelRatio) && devicePixelRatio > 0
      ? devicePixelRatio
      : Number.isFinite(scaleFactor) && scaleFactor > 0
        ? scaleFactor
        : 1;
  return { x: x / dpr, y: y / dpr };
}

export function pointInRect(point: DropPoint, rect: DropRect): boolean {
  return (
    rect.right > rect.left &&
    rect.bottom > rect.top &&
    point.x >= rect.left &&
    point.x <= rect.right &&
    point.y >= rect.top &&
    point.y <= rect.bottom
  );
}

/**
 * True when `point` falls inside `slot` and is not occluded by a higher-layer element (modal dialog,
 * sheet scrim, floating file tree, or another pane).
 */
export function isElementDropTarget(slot: DropTargetSurface, point: DropPoint, topElement: unknown): boolean {
  if (!pointInRect(point, slot.getBoundingClientRect())) return false;
  return topElement !== null && topElement !== undefined && slot.contains(topElement);
}

function stripControlChars(raw: string): string {
  let out = '';
  for (const ch of raw) {
    const code = ch.codePointAt(0) ?? 0;
    if (code >= 0x20 && code !== 0x7f) out += ch;
  }
  return out;
}

function stripWindowsVerbatimPrefix(path: string): string {
  if (path.startsWith('\\\\?\\UNC\\')) return `\\\\${path.slice(8)}`;
  if (path.startsWith('\\\\?\\') && /^[A-Za-z]:\\/u.test(path.slice(4))) return path.slice(4);
  return path;
}

function isWindowsPath(path: string): boolean {
  return WINDOWS_PATH_PREFIX.test(path) || (path.includes('\\') && !path.startsWith('/'));
}

/** Formats a single local filesystem path for terminal paste, matching Windows Terminal quoting conventions. */
export function formatDroppedPath(rawPath: string): string {
  const clean = stripWindowsVerbatimPrefix(stripControlChars(rawPath));
  if (clean.length === 0) return '';
  if (isWindowsPath(clean)) {
    if (!WINDOWS_QUOTE_CHARS.test(clean)) return clean;
    const body = !WINDOWS_DRIVE_ROOT.test(clean) && clean.endsWith('\\') ? clean.slice(0, -1) : clean;
    return `"${body.replaceAll('"', '\\"')}"`;
  }
  if (!POSIX_QUOTE_CHARS.test(clean) && !clean.startsWith('~')) return clean;
  return `'${clean.replaceAll("'", "'\\''")}'`;
}

/** Formats one or more dropped file paths into a single space-separated paste payload. */
export function formatDroppedPaths(paths: readonly string[]): string {
  const formatted: string[] = [];
  for (const raw of paths) {
    const item = formatDroppedPath(raw);
    if (item.length > 0) formatted.push(item);
  }
  return formatted.join(' ');
}

export function dropIndicatorLabel(fileCount: number): string {
  return fileCount <= 1 ? 'Paste path to file' : `Paste paths to ${String(fileCount)} files`;
}

function getDragTransfer(event: Event): Readonly<Record<string, unknown>> | null {
  const raw: unknown = Reflect.get(event, 'dataTransfer');
  return isRecord(raw) ? raw : null;
}

function hasDraggedFiles(transfer: Readonly<Record<string, unknown>> | null): boolean {
  if (transfer === null) return false;
  const types = transfer['types'];
  if (Array.isArray(types)) return types.includes('Files');
  if (!isRecord(types) || typeof types['length'] !== 'number') return false;
  for (let i = 0; i < types['length']; i += 1) {
    if (types[String(i)] === 'Files') return true;
  }
  return false;
}

/**
 * Prevents accidental page navigation when OS files are dragged or dropped onto the workbench in a
 * regular browser. Leaves events alone if a dedicated drop zone already handled them.
 */
export function installBrowserFileDropGuard(target: EventTarget): () => void {
  const onDragOver = (event: Event): void => {
    const transfer = getDragTransfer(event);
    if (event.defaultPrevented || !hasDraggedFiles(transfer)) return;
    event.preventDefault();
    if (transfer !== null) Reflect.set(transfer, 'dropEffect', 'none');
  };
  const onDrop = (event: Event): void => {
    if (event.defaultPrevented || !hasDraggedFiles(getDragTransfer(event))) return;
    event.preventDefault();
  };
  target.addEventListener('dragover', onDragOver);
  target.addEventListener('drop', onDrop);
  return () => {
    target.removeEventListener('dragover', onDragOver);
    target.removeEventListener('drop', onDrop);
  };
}

function defaultElementFromPoint(x: number, y: number): unknown {
  return typeof document === 'undefined' ? null : document.elementFromPoint(x, y);
}

interface DropSessionState {
  dragFileCount: number;
  hoverCount: number;
}

function setHoverState(state: DropSessionState, count: number, onHoverChange: (fileCount: number) => void): void {
  if (count === state.hoverCount) return;
  state.hoverCount = count;
  onHoverChange(count);
}

function handleDesktopDropEvent(
  ev: DesktopFileDropEvent,
  state: DropSessionState,
  isHit: (x: number, y: number, scaleFactor: number) => boolean,
  onDrop: (paths: readonly string[]) => void,
  onHoverChange: (fileCount: number) => void,
): void {
  if (ev.kind === 'leave') {
    state.dragFileCount = 0;
    setHoverState(state, 0, onHoverChange);
    return;
  }
  if (ev.kind === 'enter') {
    state.dragFileCount = ev.paths.length;
    setHoverState(state, isHit(ev.x, ev.y, ev.scaleFactor) ? state.dragFileCount : 0, onHoverChange);
    return;
  }
  if (ev.kind === 'over') {
    const count = state.dragFileCount > 0 ? state.dragFileCount : 1;
    setHoverState(state, isHit(ev.x, ev.y, ev.scaleFactor) ? count : 0, onHoverChange);
    return;
  }
  state.dragFileCount = 0;
  setHoverState(state, 0, onHoverChange);
  if (isHit(ev.x, ev.y, ev.scaleFactor)) onDrop(ev.paths);
}

/**
 * Connects a drop target (`slot`) to `eliv:file-drop` events emitted by `eliv-desktop`, handing over the dropped
 * paths as they are. Tracks hover state strictly while the drag cursor sits over an unoccluded region of `slot`.
 */
export function attachDesktopFileDrop(
  target: EventTarget,
  slot: DropTargetSurface,
  onDrop: (paths: readonly string[]) => void,
  onHoverChange: (fileCount: number) => void,
  options: TerminalFileDropOptions = {},
): () => void {
  const getDpr = options.getDevicePixelRatio ?? (() => globalThis.devicePixelRatio);
  const hitAt = options.elementFromPoint ?? defaultElementFromPoint;
  const state: DropSessionState = { dragFileCount: 0, hoverCount: 0 };

  const isHit = (x: number, y: number, scaleFactor: number): boolean => {
    const point = toClientPoint(x, y, scaleFactor, getDpr());
    return isElementDropTarget(slot, point, hitAt(point.x, point.y));
  };

  const onEvent = (raw: Event): void => {
    const ev = parseDesktopFileDropEvent(Reflect.get(raw, 'detail'));
    if (ev !== null) handleDesktopDropEvent(ev, state, isHit, onDrop, onHoverChange);
  };

  target.addEventListener(DESKTOP_FILE_DROP_EVENT, onEvent);
  return () => {
    target.removeEventListener(DESKTOP_FILE_DROP_EVENT, onEvent);
    state.dragFileCount = 0;
    setHoverState(state, 0, onHoverChange);
  };
}

/** Connects an active terminal slot to desktop file drops: the paths are pasted, quoted for its shell. */
export function attachTerminalFileDrop(
  target: EventTarget,
  slot: DropTargetSurface,
  onDrop: (formattedPaths: string) => void,
  onHoverChange: (fileCount: number) => void,
  options: TerminalFileDropOptions = {},
): () => void {
  const paste = (paths: readonly string[]): void => {
    const text = formatDroppedPaths(paths);
    if (text.length > 0) onDrop(text);
  };
  return attachDesktopFileDrop(target, slot, paste, onHoverChange, options);
}

/** The draft composer's drop indicator. */
export function attachDropLabel(fileCount: number): string {
  return fileCount <= 1 ? 'Attach file' : `Attach ${String(fileCount)} files`;
}
