export type PaneMode = 'closed' | 'dock' | 'sheet';
export type SheetPaneId = 'rail' | 'preview' | 'session';

export const RAIL_MIN = 220;
export const RAIL_MAX = 420;
export const RAIL_DEFAULT = 268;
export const PREVIEW_MIN = 320;
export const PREVIEW_DEFAULT = 520;
export const SESSION_MIN = 220;
export const SESSION_MAX = 440;
export const SESSION_DEFAULT = 280;
export const TERMINAL_DOCK_MIN = 440;
/** Minimum terminal width preserved when the user explicitly expands (<) or drags Files wider. */
export const TERMINAL_EXPANDED_MIN = 280;
export const SOLO_TERMINAL_CAP_THRESHOLD = 1900;
export const SOLO_TERMINAL_MAX_WIDTH = 1680;
export const PREVIEW_RATIO_MIN = 0.22;
export const PREVIEW_RATIO_MAX = 0.78;

export interface WorkbenchLayoutInput {
  readonly viewport: number;
  readonly railOpen: boolean;
  readonly railWidth: number;
  readonly railCustomized?: boolean;
  readonly previewOpen: boolean;
  readonly previewWidth: number;
  readonly previewRatio?: number | null;
  readonly previewWide: boolean;
  readonly sessionOpen: boolean;
  readonly sessionWidth?: number;
  readonly sessionCustomized?: boolean;
  readonly activeSheet?: SheetPaneId | null;
  /** The user's choice for a solo Terminal on a very wide stage: fill it instead of a centered column. */
  readonly fillSoloTerminal?: boolean;
}

export interface WorkbenchLayoutResult {
  readonly left: number;
  readonly right: number;
  readonly session: number;
  readonly railMode: PaneMode;
  readonly previewMode: PaneMode;
  readonly sessionMode: PaneMode;
  readonly railSheetWidth: number;
  readonly previewSheetWidth: number;
  readonly sessionSheetWidth: number;
  readonly railCanDock: boolean;
  readonly previewCanDock: boolean;
  readonly sessionCanDock: boolean;
  /** Files is closed and the stage is wide enough that a centered Terminal column is on offer. */
  readonly soloTerminalIsWide: boolean;
  readonly centerSoloTerminal: boolean;
  readonly terminalMaxWidth: number | null;
}

function clamp(value: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, value));
}

/** Smooth default Rail width: 268px on standard screens, scaling gently up to 340px on ultrawide. */
export function defaultRailWidthForViewport(viewport: number): number {
  return clamp(Math.round(viewport * 0.06 + 130), RAIL_DEFAULT, 340);
}

/** Smooth default Session sidebar width: 280px on standard screens, scaling gently up to 340px on ultrawide. */
export function defaultSessionWidthForViewport(viewport: number): number {
  return clamp(Math.round(viewport * 0.08 + 100), SESSION_DEFAULT, 340);
}

function resolveDesiredPreview(opts: WorkbenchLayoutInput, remaining: number): number {
  const base =
    opts.previewRatio !== null && opts.previewRatio !== undefined
      ? Math.round(remaining * clamp(opts.previewRatio, PREVIEW_RATIO_MIN, PREVIEW_RATIO_MAX))
      : opts.viewport > 1800
        ? Math.max(opts.previewWidth, Math.round(remaining * 0.48))
        : opts.previewWidth;
  if (!opts.previewWide) return base;
  return Math.max(base + 180, Math.floor(remaining * 0.72));
}

function resolveDockFlags(
  opts: WorkbenchLayoutInput,
  vp: number,
): {
  readonly dockPreview: boolean;
  readonly dockRail: boolean;
  readonly dockSession: boolean;
  readonly previewCanDock: boolean;
  readonly railCanDock: boolean;
  readonly sessionCanDock: boolean;
} {
  let avail = Math.max(0, vp - TERMINAL_DOCK_MIN);
  const previewCanDock = avail >= PREVIEW_MIN;
  const dockPreview = opts.previewOpen && previewCanDock;
  if (dockPreview) avail -= PREVIEW_MIN;

  const railCanDock = avail >= RAIL_MIN;
  const dockRail = opts.railOpen && railCanDock;
  if (dockRail) avail -= RAIL_MIN;

  const sessionCanDock = avail >= SESSION_MIN;
  const dockSession = opts.sessionOpen && sessionCanDock;
  return { dockPreview, dockRail, dockSession, previewCanDock, railCanDock, sessionCanDock };
}

function resolveDockedWidths(
  opts: WorkbenchLayoutInput,
  vp: number,
  dockRail: boolean,
  dockPreview: boolean,
  dockSession: boolean,
): { readonly left: number; readonly right: number; readonly session: number } {
  const desiredRail = opts.railCustomized === true ? opts.railWidth : defaultRailWidthForViewport(vp);
  const desiredSession =
    opts.sessionCustomized === true && opts.sessionWidth !== undefined
      ? opts.sessionWidth
      : defaultSessionWidthForViewport(vp);

  const reservedForFiles = dockPreview ? PREVIEW_MIN : 0;
  const reservedForSession = dockSession ? SESSION_MIN : 0;
  const leftMax = Math.min(
    RAIL_MAX,
    Math.max(RAIL_MIN, vp - TERMINAL_DOCK_MIN - reservedForFiles - reservedForSession),
  );
  const left = dockRail ? clamp(desiredRail, RAIL_MIN, leftMax) : 0;

  const sessionMax = Math.min(SESSION_MAX, Math.max(SESSION_MIN, vp - TERMINAL_DOCK_MIN - left - reservedForFiles));
  const session = dockSession ? clamp(desiredSession, SESSION_MIN, sessionMax) : 0;

  const remaining = Math.max(0, vp - left - session);
  const userSizedPreview = opts.previewWide || (opts.previewRatio !== null && opts.previewRatio !== undefined);
  const terminalFloor = userSizedPreview ? TERMINAL_EXPANDED_MIN : TERMINAL_DOCK_MIN;
  const rightMax = Math.max(PREVIEW_MIN, remaining - terminalFloor);
  const right = dockPreview ? clamp(resolveDesiredPreview(opts, remaining), PREVIEW_MIN, rightMax) : 0;
  return { left, right, session };
}

/**
 * Computes continuous docked + edge-sheet workbench geometry from 380px mobile-like widths up to 5120x1440.
 * Priority order for docked space beside a >=440px Terminal: Files -> Rail -> Session.
 * Any open pane that cannot fit docked promotes to an edge sheet only when explicitly selected via `activeSheet`
 * (tucking cleanly on viewport shrink without destroying the user's wide-screen docked preferences).
 */
export function computeWorkbenchLayout(opts: WorkbenchLayoutInput): WorkbenchLayoutResult {
  const vp = Math.max(320, Math.floor(opts.viewport));
  const flags = resolveDockFlags(opts, vp);
  const { left, right, session } = resolveDockedWidths(opts, vp, flags.dockRail, flags.dockPreview, flags.dockSession);

  const sheet = opts.activeSheet ?? null;
  const railMode: PaneMode = flags.dockRail ? 'dock' : sheet === 'rail' ? 'sheet' : 'closed';
  const previewMode: PaneMode = flags.dockPreview
    ? 'dock'
    : sheet === 'preview' && opts.previewOpen
      ? 'sheet'
      : 'closed';
  const sessionMode: PaneMode = flags.dockSession
    ? 'dock'
    : sheet === 'session' && opts.sessionOpen
      ? 'sheet'
      : 'closed';

  const narrowSheet = vp <= 560;
  const railSheetWidth = narrowSheet
    ? Math.min(Math.max(340, opts.railWidth), Math.round(vp * 0.86))
    : Math.min(Math.max(RAIL_MIN, opts.railWidth), Math.round(vp * 0.86));
  const previewSheetWidth = narrowSheet ? vp : Math.min(Math.max(420, opts.previewWidth), vp);
  const sessionSheetWidth = narrowSheet ? vp : Math.min(Math.max(320, opts.sessionWidth ?? SESSION_DEFAULT), vp);

  const centerWidth = Math.max(0, vp - left - right - session);
  const soloTerminalIsWide = !flags.dockPreview && centerWidth > SOLO_TERMINAL_CAP_THRESHOLD;
  const centerSoloTerminal = soloTerminalIsWide && opts.fillSoloTerminal !== true;

  return {
    left,
    right,
    session,
    railMode,
    previewMode,
    sessionMode,
    railSheetWidth,
    previewSheetWidth,
    sessionSheetWidth,
    railCanDock: flags.railCanDock,
    previewCanDock: flags.previewCanDock,
    sessionCanDock: flags.sessionCanDock,
    soloTerminalIsWide,
    centerSoloTerminal,
    terminalMaxWidth: centerSoloTerminal ? SOLO_TERMINAL_MAX_WIDTH : null,
  };
}
