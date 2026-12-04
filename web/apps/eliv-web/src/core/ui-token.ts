import { invokeDesktop, isDesktopHost } from './desktop';

export const UI_TOKEN_HEADER = 'x-eliv-ui-token';

let cachedToken: string | null = null;
let inflightDesktop: Promise<string | null> | null = null;

/**
 * Extracts `#ui_token=<token>` from a URL hash string (used in standalone `eliv serve` mode)
 * and returns the extracted token plus the cleaned remaining hash.
 */
export function parseHashUiToken(hash: string): { readonly token: string | null; readonly restHash: string } {
  const raw = hash.startsWith('#') ? hash.slice(1) : hash;
  if (raw === '') return { token: null, restHash: '' };
  const params = new URLSearchParams(raw);
  const token = params.get('ui_token')?.trim() ?? '';
  if (token === '') return { token: null, restHash: hash };
  params.delete('ui_token');
  const next = params.toString();
  return { token, restHash: next === '' ? '' : `#${next}` };
}

/**
 * Captures `#ui_token=` from `globalThis.location.hash` into module memory and immediately strips
 * it from the address bar via `history.replaceState` (zero browser storage).
 */
export function captureUrlUiToken(): string | null {
  const loc = Reflect.get(globalThis, 'location') as Location | undefined;
  if (loc === undefined) return cachedToken;
  const parsed = parseHashUiToken(loc.hash);
  if (parsed.token !== null) {
    cachedToken = parsed.token;
    const hist = Reflect.get(globalThis, 'history') as History | undefined;
    if (hist !== undefined && typeof hist.replaceState === 'function') {
      const cleanUrl = `${loc.pathname}${loc.search}${parsed.restHash}`;
      hist.replaceState(null, '', cleanUrl);
    }
  }
  return cachedToken;
}

/**
 * Returns the per-launch `ELIV_UI_TOKEN` from memory, `#ui_token=` fragment, or Tauri's
 * origin-scoped `get_ui_token` IPC command when running inside `eliv-desktop`.
 */
export function resolveUiToken(): Promise<string | null> {
  if (cachedToken !== null) return Promise.resolve(cachedToken);
  const fromUrl = captureUrlUiToken();
  if (fromUrl !== null) return Promise.resolve(fromUrl);
  if (!isDesktopHost()) return Promise.resolve(null);
  inflightDesktop ??= invokeDesktop('get_ui_token', {})
    .then((res) => {
      if (typeof res === 'string' && res.trim() !== '') {
        cachedToken = res.trim();
        return cachedToken;
      }
      return null;
    })
    .catch(() => null)
    .finally(() => {
      inflightDesktop = null;
    });
  return inflightDesktop;
}

export function hasCachedUiToken(): boolean {
  return cachedToken !== null;
}

/** Test-only helper to seed or reset the in-memory UI token. */
export function setUiTokenForTests(token: string | null): void {
  cachedToken = token;
  inflightDesktop = null;
}
