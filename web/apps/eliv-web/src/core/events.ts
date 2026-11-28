/* oxlint-disable prefer-readonly-parameter-types -- WebSocket MessageEvent is a browser DOM event type */
import type { EventsClientControl, ServerEvent } from './types';

function isServerEvent(value: unknown): value is ServerEvent {
  return typeof value === 'object' && value !== null && 'type' in value && typeof value.type === 'string';
}

export interface EventSocketHandlers {
  readonly onConnected: (connected: boolean) => void;
  readonly onEvent: (event: ServerEvent) => void;
  readonly onReconnect: () => void;
}

export interface EventSocketHandle {
  readonly send: (control: EventsClientControl) => void;
  readonly close: () => void;
}

/** Connects to `/ws/events` with bounded exponential backoff and bidirectional control frames. */
export function openEventSocket(url: string, handlers: EventSocketHandlers): EventSocketHandle {
  let disposed = false;
  let ws: WebSocket | null = null;
  let timer: ReturnType<typeof setTimeout> | null = null;
  let delay = 500;

  const connect = (): void => {
    if (disposed) return;
    ws = new WebSocket(url);
    ws.addEventListener('open', () => {
      handlers.onConnected(true);
      delay = 500;
    });
    ws.addEventListener('message', (msg) => {
      if (typeof msg.data !== 'string') return;
      try {
        const parsed: unknown = JSON.parse(msg.data);
        if (isServerEvent(parsed)) handlers.onEvent(parsed);
      } catch {
        // Ignore malformed frame.
      }
    });
    ws.addEventListener('close', () => {
      handlers.onConnected(false);
      if (disposed) return;
      const wait = delay;
      delay = Math.min(5000, Math.round(delay * 1.5));
      timer = setTimeout(() => {
        handlers.onReconnect();
        connect();
      }, wait);
    });
  };

  connect();
  return {
    send(control: EventsClientControl): void {
      if (ws?.readyState === WebSocket.OPEN) {
        ws.send(JSON.stringify(control));
      }
    },
    close(): void {
      disposed = true;
      if (timer !== null) clearTimeout(timer);
      ws?.close();
      ws = null;
    },
  };
}
