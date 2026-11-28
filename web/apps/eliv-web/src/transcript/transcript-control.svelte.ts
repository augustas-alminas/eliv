/* oxlint-disable prefer-readonly-parameter-types -- manages paginated transcript loading and inline expandable work runs */
import { tick } from 'svelte';
import { copyText, type Toaster } from 'veil-ui';
import type { AnchoredTranscript, TranscriptBlock, TranscriptItem, WorkbenchStore } from '$core';

export function formatTokenCount(count: number): string {
  if (count >= 1_000_000) return `${(count / 1_000_000).toFixed(1)}M`;
  if (count >= 1000) return `${(count / 1000).toFixed(1)}k`;
  return String(count);
}

export function formatArgs(args: unknown): string {
  if (typeof args === 'string') return args;
  try {
    return JSON.stringify(args, null, 2);
  } catch {
    return String(args);
  }
}

export function turnPlainText(item: TranscriptItem): string {
  return item.blocks
    .filter((b): b is Extract<TranscriptBlock, { readonly kind: 'text' }> => b.kind === 'text')
    .map((b) => b.text)
    .join('\n\n');
}

export function isNearBottom(el: HTMLElement | undefined): boolean {
  if (el === undefined) return true;
  return el.scrollHeight - el.scrollTop - el.clientHeight < 120;
}

const PAGE_SIZE = 40;

/** Turns after the loaded window: a transcript opened at a search hit does not reach its end. */
export function laterTurns(doc: AnchoredTranscript): number {
  return Math.max(0, doc.total_items - doc.start_index - doc.items.length);
}

export class TranscriptControl {
  doc = $state<AnchoredTranscript | null>(null);
  loading = $state(false);
  loadingEarlier = $state(false);
  loadingLater = $state(false);
  /** The turn a search hit opened the transcript at, and a counter that asks the view to scroll to it. */
  anchorId = $state<string | null>(null);
  anchorSeq = $state(0);
  #anchoredId: string | null = null;
  error = $state<string | null>(null);
  expandedKeys = $state<ReadonlySet<string>>(new Set());
  scrollBottomSeq = $state(0);
  #loadedId: string | null = null;

  toggleExpanded(key: string): void {
    const next = new Set(this.expandedKeys);
    if (next.has(key)) next.delete(key);
    else next.add(key);
    this.expandedKeys = next;
  }

  async load(store: WorkbenchStore, sessionId: string, force = false, scrollToBottom = true): Promise<void> {
    if (!force && this.#loadedId === sessionId && this.doc !== null) return;
    // A window opened at a search hit stays until the user refreshes or leaves the session.
    if (!force && this.#anchoredId === sessionId) return;
    this.#anchoredId = null;
    this.anchorId = null;
    if (this.#loadedId !== sessionId) this.doc = null;
    this.loading = true;
    this.error = null;
    try {
      const next = await store.api.getTranscript(sessionId, { limit: PAGE_SIZE });
      if (store.selectedSessionId === sessionId) {
        this.doc = next;
        this.#loadedId = sessionId;
        this.expandedKeys = new Set();
        if (scrollToBottom) this.scrollBottomSeq += 1;
      }
    } catch (err) {
      if (store.selectedSessionId === sessionId) {
        this.error = err instanceof Error ? err.message : 'Could not load transcript';
        this.doc = null;
      }
    } finally {
      this.loading = false;
    }
  }

  /** Opens the transcript at the turn holding `line` (a search hit) instead of at its end. */
  async loadAround(store: WorkbenchStore, sessionId: string, line: number): Promise<void> {
    this.#anchoredId = sessionId;
    if (this.#loadedId !== sessionId) this.doc = null;
    this.loading = true;
    this.error = null;
    try {
      const next = await store.api.getTranscript(sessionId, { limit: PAGE_SIZE, around_line: line });
      if (store.selectedSessionId !== sessionId || this.#anchoredId !== sessionId) return;
      this.doc = next;
      this.#loadedId = sessionId;
      this.expandedKeys = new Set();
      this.anchorId = next.items[(next.anchor_index ?? next.start_index) - next.start_index]?.id ?? null;
      this.anchorSeq += 1;
    } catch (err) {
      if (store.selectedSessionId === sessionId) {
        this.error = err instanceof Error ? err.message : 'Could not load transcript';
        this.doc = null;
      }
    } finally {
      this.loading = false;
    }
  }

  async loadLater(store: WorkbenchStore, sessionId: string): Promise<void> {
    const current = this.doc;
    if (current === null || laterTurns(current) === 0 || this.loadingLater) return;
    this.loadingLater = true;
    try {
      const after = current.start_index + current.items.length;
      const later = await store.api.getTranscript(sessionId, { limit: PAGE_SIZE, after });
      if (store.selectedSessionId === sessionId && this.doc !== null) {
        this.doc = { ...this.doc, total_items: later.total_items, items: [...this.doc.items, ...later.items] };
      }
    } finally {
      this.loadingLater = false;
    }
  }

  async loadEarlier(store: WorkbenchStore, sessionId: string, scroller?: HTMLElement): Promise<void> {
    const current = this.doc;
    if (current === null || !current.has_more || this.loadingEarlier) return;
    this.loadingEarlier = true;
    try {
      const older = await store.api.getTranscript(sessionId, { limit: PAGE_SIZE, before: current.start_index });
      if (store.selectedSessionId === sessionId && this.doc !== null) {
        const prevHeight = scroller?.scrollHeight ?? 0;
        const prevTop = scroller?.scrollTop ?? 0;
        this.doc = {
          ...this.doc,
          start_index: older.start_index,
          has_more: older.has_more,
          items: [...older.items, ...this.doc.items],
        };
        if (scroller !== undefined) {
          await tick();
          scroller.scrollTop = prevTop + (scroller.scrollHeight - prevHeight);
        }
      }
    } finally {
      this.loadingEarlier = false;
    }
  }

  async copyTurn(item: TranscriptItem, toaster: Toaster): Promise<void> {
    const text = turnPlainText(item);
    if (text === '') return;
    await copyText(text);
    toaster.show('Copied');
  }

  async resume(store: WorkbenchStore, sessionId: string, toaster: Toaster): Promise<void> {
    try {
      await store.resumeSession(sessionId);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Resume failed');
    }
  }
}
