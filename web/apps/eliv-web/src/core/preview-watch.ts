import type { EventSocketHandle } from './events';

/** Tracks the `/ws/events` watches of the shown preview file across reconnects. */
export class PreviewWatchClient {
  #socket: EventSocketHandle | null = null;
  #paths: readonly string[] = [];
  #sessionId: string | undefined;

  attach(socket: EventSocketHandle): void {
    this.#socket = socket;
  }

  detach(socket: EventSocketHandle): void {
    if (this.#socket === socket) this.#socket = null;
  }

  resync(): void {
    for (const path of this.#paths) this.#send(path);
  }

  watch(paths: readonly string[], sessionId?: string): void {
    const kept = sessionId === this.#sessionId ? this.#paths.filter((path) => paths.includes(path)) : [];
    if (kept.length === this.#paths.length && kept.length === paths.length) return;
    for (const path of this.#paths) {
      if (!kept.includes(path)) this.#socket?.send({ type: 'preview.unwatch', path });
    }
    this.#paths = paths;
    this.#sessionId = sessionId;
    for (const path of paths) {
      if (!kept.includes(path)) this.#send(path);
    }
  }

  #send(path: string): void {
    this.#socket?.send({
      type: 'preview.watch',
      path,
      ...(this.#sessionId === undefined ? {} : { session_id: this.#sessionId }),
    });
  }
}
