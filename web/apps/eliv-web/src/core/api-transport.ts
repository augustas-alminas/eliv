import type { RequestOptions } from './api-inputs';

export function defaultBaseUrl(): string {
  const configured: unknown = import.meta.env['VITE_ELIV_URL'];
  if (typeof configured === 'string' && configured.trim() !== '') {
    return configured.replace(/\/+$/u, '');
  }
  return globalThis.location.origin;
}

export function toWsBase(baseUrl: string): string {
  if (baseUrl.startsWith('https://')) return `wss://${baseUrl.slice('https://'.length)}`;
  if (baseUrl.startsWith('http://')) return `ws://${baseUrl.slice('http://'.length)}`;
  return baseUrl;
}

export async function requestJson<T>(baseUrl: string, path: string, options?: RequestOptions): Promise<T> {
  const response = await fetch(`${baseUrl}${path}`, {
    method: options?.method ?? 'GET',
    body: options?.body ?? null,
    headers: { 'content-type': 'application/json' },
  });
  if (!response.ok) {
    throw new Error(parseErrorMessage(response.status, await response.text()));
  }
  const payload: unknown = await response.json();
  /* oxlint-disable-next-line typescript/no-unsafe-type-assertion -- trusted local eliv-server JSON contract */
  return payload as T;
}

export async function requestVoid(baseUrl: string, path: string, options?: RequestOptions): Promise<void> {
  const response = await fetch(`${baseUrl}${path}`, {
    method: options?.method ?? 'GET',
    body: options?.body ?? null,
    headers: options?.body === undefined ? {} : { 'content-type': 'application/json' },
  });
  if (!response.ok) {
    throw new Error(parseErrorMessage(response.status, await response.text()));
  }
}

/** The daemon's `{ "error": … }` message for a failed request, or the HTTP status when it sent none. */
export function parseErrorMessage(status: number, bodyText: string): string {
  try {
    const data: unknown = JSON.parse(bodyText);
    if (typeof data === 'object' && data !== null && 'error' in data) {
      const msg: unknown = data.error;
      if (typeof msg === 'string' && msg.length > 0) return msg;
    }
  } catch {
    // Non-JSON error body; fall back to HTTP status text.
  }
  return `Request failed (${String(status)})`;
}
