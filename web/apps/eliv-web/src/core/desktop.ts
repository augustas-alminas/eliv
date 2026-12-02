interface TauriWindowHandle {
  readonly startDragging?: () => Promise<void>;
  readonly minimize?: () => Promise<void>;
  readonly toggleMaximize?: () => Promise<void>;
  readonly isMaximized?: () => Promise<boolean>;
  readonly close?: () => Promise<void>;
  readonly setFocus?: () => Promise<void>;
}

const TAURI_GLOBAL_KEY = '__TAURI__';

function isRecord(value: unknown): value is Readonly<Record<string, unknown>> {
  return typeof value === 'object' && value !== null;
}

function getTauriWindow(): TauriWindowHandle | null {
  const tauri: unknown = Reflect.get(globalThis, TAURI_GLOBAL_KEY);
  if (!isRecord(tauri)) return null;
  const winMod: unknown = Reflect.get(tauri, 'window');
  if (!isRecord(winMod)) return null;
  const getter: unknown = Reflect.get(winMod, 'getCurrentWindow');
  if (typeof getter !== 'function') return null;
  try {
    const handle: unknown = Reflect.apply(getter, winMod, []);
    return isRecord(handle) ? handle : null;
  } catch {
    return null;
  }
}

/** True when running inside the Tauri desktop shell (which exposes the Tauri window global). */
export function isDesktopHost(): boolean {
  return getTauriWindow() !== null;
}

export function startWindowDrag(): void {
  const win = getTauriWindow();
  if (typeof win?.startDragging !== 'function') return;
  void win.startDragging().catch(() => {
    // Ignore drag cancellation.
  });
}

export function minimizeWindow(): void {
  const win = getTauriWindow();
  if (typeof win?.minimize !== 'function') return;
  void win.minimize().catch(() => {});
}

export async function toggleMaximizeWindow(): Promise<boolean> {
  const win = getTauriWindow();
  if (typeof win?.toggleMaximize !== 'function') return false;
  try {
    await win.toggleMaximize();
    return typeof win.isMaximized === 'function' ? await win.isMaximized() : false;
  } catch {
    return false;
  }
}

export async function isWindowMaximized(): Promise<boolean> {
  const win = getTauriWindow();
  if (typeof win?.isMaximized !== 'function') return false;
  try {
    return await win.isMaximized();
  } catch {
    return false;
  }
}

export function closeWindow(): void {
  const win = getTauriWindow();
  if (typeof win?.close !== 'function') return;
  void win.close().catch(() => {});
}

export function focusWindow(): void {
  const win = getTauriWindow();
  if (typeof win?.setFocus !== 'function') return;
  void win.setFocus().catch(() => {});
}

export interface DesktopUpdateCheck {
  readonly status: 'up_to_date' | 'available' | 'ready' | 'unconfigured';
  readonly current_version: string;
  readonly channel?: string;
  readonly version?: string;
  readonly date?: string;
  readonly body?: string;
  readonly release_url?: string;
}

export interface DesktopUpdateDownload {
  readonly version: string;
  readonly channel?: string;
  readonly date?: string;
  readonly body?: string;
  readonly release_url?: string;
  readonly bytes_len: number;
}

export interface DesktopUpdateProgress {
  readonly version: string;
  readonly downloaded: number;
  readonly total: number | null;
}

function optionalString(raw: Readonly<Record<string, unknown>>, key: string): string | undefined {
  const val = raw[key];
  return typeof val === 'string' ? val : undefined;
}

/** Checks GitHub Releases for a signed desktop update via the Tauri desktop shell. */
export async function checkDesktopUpdate(): Promise<DesktopUpdateCheck> {
  const raw = await invokeDesktop('check_update', {});
  if (!isRecord(raw) || typeof raw['status'] !== 'string' || typeof raw['current_version'] !== 'string') {
    throw new Error('Unexpected response from desktop updater');
  }
  const status = raw['status'];
  if (status !== 'up_to_date' && status !== 'available' && status !== 'ready' && status !== 'unconfigured') {
    throw new Error('Unexpected updater status');
  }
  const channel = optionalString(raw, 'channel');
  const version = optionalString(raw, 'version');
  const date = optionalString(raw, 'date');
  const body = optionalString(raw, 'body');
  const releaseUrl = optionalString(raw, 'release_url');
  return {
    status,
    current_version: raw['current_version'],
    ...(channel === undefined ? {} : { channel }),
    ...(version === undefined ? {} : { version }),
    ...(date === undefined ? {} : { date }),
    ...(body === undefined ? {} : { body }),
    ...(releaseUrl === undefined ? {} : { release_url: releaseUrl }),
  };
}

/** Downloads and Ed25519-verifies the available update without touching the running daemon. */
export async function downloadDesktopUpdate(): Promise<DesktopUpdateDownload> {
  const raw = await invokeDesktop('download_update', {});
  if (!isRecord(raw) || typeof raw['version'] !== 'string' || typeof raw['bytes_len'] !== 'number') {
    throw new Error('Unexpected response from desktop update download');
  }
  const channel = optionalString(raw, 'channel');
  const date = optionalString(raw, 'date');
  const body = optionalString(raw, 'body');
  const releaseUrl = optionalString(raw, 'release_url');
  return {
    version: raw['version'],
    bytes_len: raw['bytes_len'],
    ...(channel === undefined ? {} : { channel }),
    ...(date === undefined ? {} : { date }),
    ...(body === undefined ? {} : { body }),
    ...(releaseUrl === undefined ? {} : { release_url: releaseUrl }),
  };
}

/** Shuts down the managed daemon cleanly and applies the previously staged desktop update. */
export async function applyDesktopUpdate(): Promise<void> {
  await invokeDesktop('apply_update', {});
}

/** Parses an `eliv:update-progress` CustomEvent detail payload emitted by `eliv-desktop`. */
export function parseDesktopUpdateProgress(detail: unknown): DesktopUpdateProgress | null {
  if (!isRecord(detail)) return null;
  if (typeof detail['version'] !== 'string' || typeof detail['downloaded'] !== 'number') return null;
  const total = typeof detail['total'] === 'number' ? detail['total'] : null;
  return { version: detail['version'], downloaded: detail['downloaded'], total };
}

/** Runs a command of the desktop process and returns its result; throws its failure, or outside the desktop app. */
export async function invokeDesktop(cmd: string, args: Readonly<Record<string, unknown>>): Promise<unknown> {
  const tauri: unknown = Reflect.get(globalThis, TAURI_GLOBAL_KEY);
  const core: unknown = isRecord(tauri) ? Reflect.get(tauri, 'core') : undefined;
  const invoke: unknown = isRecord(core) ? Reflect.get(core, 'invoke') : undefined;
  if (typeof invoke !== 'function') throw new Error('Runs only in the ELIV desktop app');
  try {
    return await Promise.resolve(Reflect.apply(invoke, core, [cmd, args]));
  } catch (err) {
    throw new Error(typeof err === 'string' ? err : `${cmd} failed`, { cause: err });
  }
}

async function invokeTauri(cmd: string, args: Readonly<Record<string, unknown>>): Promise<boolean> {
  try {
    await invokeDesktop(cmd, args);
    return true;
  } catch {
    return false;
  }
}

/** Requests browser notification permission when outside Tauri (user-gesture safe). */
export async function requestNotificationPermission(): Promise<boolean> {
  if (isDesktopHost()) return true;
  if (typeof Notification === 'undefined') return false;
  if (Notification.permission === 'granted') return true;
  if (Notification.permission === 'denied') return false;
  try {
    return (await Notification.requestPermission()) === 'granted';
  } catch {
    return false;
  }
}

/** Sends a desktop notification via Tauri when hosted in `eliv-desktop`, else falls back to the Web Notification API. */
export async function sendDesktopNotification(
  title: string,
  body: string,
  onSelect?: () => void,
  requestIfPrompt = false,
): Promise<boolean> {
  if (isDesktopHost()) {
    return invokeTauri('plugin:notification|notify', { options: { title, body } });
  }
  if (typeof Notification === 'undefined') return false;
  let granted = Notification.permission === 'granted';
  if (!granted && requestIfPrompt && Notification.permission === 'default') {
    granted = await requestNotificationPermission();
  }
  if (!granted) return false;
  try {
    const note = new Notification(title, { body });
    if (typeof note.addEventListener === 'function') {
      note.addEventListener('click', () => {
        globalThis.focus();
        onSelect?.();
        note.close();
      });
    }
    return true;
  } catch {
    return false;
  }
}
