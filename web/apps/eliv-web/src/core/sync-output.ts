/* oxlint-disable typescript/prefer-readonly-parameter-types -- streams live Uint8Array PTY frames */

// DEC Private Mode 2026: Begin Synchronized Update (ESC [ ? 2026 h) and End (ESC [ ? 2026 l), 8 bytes each.
const ESU = new Uint8Array([0x1b, 0x5b, 0x3f, 0x32, 0x30, 0x32, 0x36, 0x6c]);
const SYNC_MARKER_BYTES = 8;
const CURSOR_MARKER_BYTES = 6;
const ESC = 0x1b;
const MAX_BUFFER_BYTES = 256 * 1024;
const SAFETY_FLUSH_MS = 32;
// WORKAROUND(Windows ConPTY / conhost.exe): ConPTY breaks DEC 2026 (BSU..ESU) atomicity on redraws,
// forwarding standalone ESC[2J/3J, empty BSU+2J+ESU / BSU+?25l+ESU pairs, and blank ESC[K\r\n sweeps
// immediately while holding the painted characters and matching ESC[?25h for its 16-40ms VtEngine tick.
// We hold screen-clearing and bare cursor-hiding bursts up to 60ms until painted content or ESC[?25h arrives
// so xterm.js never flashes black, collapses scrollback, or flickers the caret mid-redraw.
// Trade-off: adds <=60ms latency to a genuine empty `cls`/`clear` or bare cursor hide when no paint follows.
// Removable once Windows ships a pass-through ConPTY that preserves DEC 2026 frame boundaries end-to-end.
const CLEAR_REPAINT_HOLD_MS = 60;
const FALLBACK_FRAME_MS = 16;

function lastIndexOfSeq(haystack: Uint8Array, needle: Uint8Array): number {
  for (let i = haystack.length - needle.length; i >= 0; i -= 1) {
    let matched = true;
    for (let j = 0; j < needle.length; j += 1) {
      if (haystack[i + j] !== needle[j]) {
        matched = false;
        break;
      }
    }
    if (matched) return i;
  }
  return -1;
}

/** Last occurrences in a chunk; every field is -1 when absent. */
interface FrameMarkers {
  readonly bsu: number;
  readonly esuEnd: number;
  readonly clearEnd: number;
  readonly hideCursorEnd: number;
  readonly showCursorEnd: number;
}

function isSyncMarkerBody(chunk: Uint8Array, esc: number): boolean {
  return (
    chunk[esc + 1] === 0x5b &&
    chunk[esc + 2] === 0x3f &&
    chunk[esc + 3] === 0x32 &&
    chunk[esc + 4] === 0x30 &&
    chunk[esc + 5] === 0x32 &&
    chunk[esc + 6] === 0x36
  );
}

function isCursorMarkerBody(chunk: Uint8Array, esc: number): boolean {
  return chunk[esc + 1] === 0x5b && chunk[esc + 2] === 0x3f && chunk[esc + 3] === 0x32 && chunk[esc + 4] === 0x35;
}

function trailingHoldEnd(markers: FrameMarkers): number {
  const hideEnd = markers.hideCursorEnd > markers.showCursorEnd ? markers.hideCursorEnd : -1;
  return Math.max(markers.clearEnd, hideEnd);
}

/** Finds every marker the buffer cares about in one backward pass using native ESC byte jumps. */
function scanFrameMarkers(chunk: Uint8Array): FrameMarkers {
  let bsu = -1;
  let esuEnd = -1;
  let clearEnd = -1;
  let hideCursorEnd = -1;
  let showCursorEnd = -1;
  let esc = chunk.lastIndexOf(ESC);
  while (esc !== -1) {
    const kind = chunk[esc + 2];
    if (kind === 0x3f) {
      if (isSyncMarkerBody(chunk, esc)) {
        const final = chunk[esc + 7];
        if (final === 0x68 && bsu === -1) bsu = esc;
        else if (final === 0x6c && esuEnd === -1) esuEnd = esc + SYNC_MARKER_BYTES;
      } else if (isCursorMarkerBody(chunk, esc)) {
        const final = chunk[esc + 5];
        if (final === 0x6c && hideCursorEnd === -1) hideCursorEnd = esc + CURSOR_MARKER_BYTES;
        else if (final === 0x68 && showCursorEnd === -1) showCursorEnd = esc + CURSOR_MARKER_BYTES;
      }
    } else if (
      clearEnd === -1 &&
      (kind === 0x32 || kind === 0x33) &&
      chunk[esc + 1] === 0x5b &&
      chunk[esc + 3] === 0x4a
    ) {
      clearEnd = esc + 4;
    }
    if (esc === 0 || (bsu !== -1 && esuEnd !== -1 && clearEnd !== -1 && hideCursorEnd !== -1 && showCursorEnd !== -1)) {
      break;
    }
    esc = chunk.lastIndexOf(ESC, esc - 1);
  }
  return { bsu, esuEnd, clearEnd, hideCursorEnd, showCursorEnd };
}

function skipEscapeSequence(chunk: Uint8Array, start: number): number {
  const next = chunk[start + 1];
  if (next === undefined) return chunk.length;
  if (next === 0x5b) {
    // CSI: ESC [ <0x20..0x3f>* <0x40..0x7e>
    let i = start + 2;
    while (i < chunk.length) {
      const b = chunk[i] ?? 0;
      i += 1;
      if (b >= 0x40 && b <= 0x7e) return i;
    }
    return chunk.length;
  }
  if (next === 0x5d) {
    // OSC: ESC ] ... (BEL | ST)
    let i = start + 2;
    while (i < chunk.length) {
      const b = chunk[i] ?? 0;
      if (b === 0x07) return i + 1;
      if (b === 0x1b && chunk[i + 1] === 0x5c) return i + 2;
      i += 1;
    }
    return chunk.length;
  }
  return Math.min(chunk.length, start + 2);
}

/** Returns true when `chunk[from..]` contains any printable non-space glyph outside ANSI escape sequences. */
function hasVisibleContentAfter(chunk: Uint8Array, from: number): boolean {
  let i = from;
  while (i < chunk.length) {
    const b = chunk[i] ?? 0;
    if (b === 0x1b) {
      i = skipEscapeSequence(chunk, i);
      continue;
    }
    if (b > 0x20 && b !== 0x7f) return true;
    i += 1;
  }
  return false;
}

function concatChunks(chunks: readonly Uint8Array[], total: number): Uint8Array {
  if (chunks.length === 1 && chunks[0] !== undefined) return chunks[0];
  const merged = new Uint8Array(total);
  let offset = 0;
  for (const part of chunks) {
    merged.set(part, offset);
    offset += part.length;
  }
  return merged;
}

function canUseAnimationFrame(): boolean {
  return (
    typeof globalThis.requestAnimationFrame === 'function' && (typeof document === 'undefined' || !document.hidden)
  );
}

/**
 * Coalesces DEC Mode 2026 synchronized frames, vsync-aligned multi-chunk bursts, and split clear-then-repaint
 * frames (for Windows ConPTY, which forwards ESC[2J/3J and empty BSU/ESU pairs 16-25ms before its VtEngine
 * flushes the painted characters) so xterm.js renders one atomic write without black-screen flicker or
 * scrollback-collapse jumps.
 */
export class SyncOutputBuffer {
  readonly #onFlush: (data: Uint8Array) => void;
  #syncActive = false;
  #syncHoldPending = false;
  #awaitingRepaint = false;
  #chunks: Uint8Array[] = [];
  #totalBytes = 0;
  #tail: Uint8Array = new Uint8Array(0);
  #timer: ReturnType<typeof setTimeout> | null = null;
  #rafId: number | null = null;

  constructor(onFlush: (data: Uint8Array) => void) {
    this.#onFlush = onFlush;
  }

  push(chunk: Uint8Array): void {
    if (chunk.length === 0) return;

    const markers = scanFrameMarkers(chunk);
    if (this.#syncActive) {
      this.#pushInSync(chunk, markers);
      return;
    }

    // While holding a split ConPTY clear or cursor-hide prologue, keep absorbing intervening empty
    // BSU/ESU markers instead of flushing the held hide/clear prematurely before the repaint arrives.
    if (this.#awaitingRepaint) {
      this.#queueFrame(chunk, markers);
      return;
    }

    // A frame that begins here and has not ended yet: flush what precedes it, then hold the frame.
    const { bsu } = markers;
    if (bsu !== -1 && markers.esuEnd <= bsu) {
      if (bsu > 0) {
        this.#chunks.push(chunk.subarray(0, bsu));
        this.#totalBytes += bsu;
      }
      this.#flushNow();
      this.#startSync(chunk.subarray(bsu));
      return;
    }

    // Small single-keystroke echoes (< 64 bytes) without a screen clear or cursor hide flush immediately.
    if (this.#chunks.length === 0 && chunk.length < 64 && trailingHoldEnd(markers) === -1) {
      this.#onFlush(chunk);
      return;
    }

    this.#queueFrame(chunk, markers);
  }

  flush(): void {
    this.#flushNow();
  }

  reset(): void {
    this.#clearScheduled();
    this.#syncActive = false;
    this.#syncHoldPending = false;
    this.#awaitingRepaint = false;
    this.#chunks = [];
    this.#totalBytes = 0;
    this.#tail = new Uint8Array(0);
  }

  #pushInSync(chunk: Uint8Array, markers: FrameMarkers): void {
    const esuEnd = markers.esuEnd === -1 ? this.#findSplitEsuEnd(chunk) : markers.esuEnd;
    if (esuEnd !== -1) {
      const nextBsu = markers.bsu;
      if (nextBsu >= esuEnd) {
        this.#chunks.push(chunk.subarray(0, nextBsu));
        this.#totalBytes += nextBsu;
        this.#flushNow();
        this.#startSync(chunk.subarray(nextBsu));
        return;
      }
      this.#chunks.push(chunk);
      this.#totalBytes += chunk.length;
      this.#updateSyncHold(chunk, markers);
      if (this.#syncHoldPending) {
        this.#syncActive = false;
        this.#syncHoldPending = false;
        this.#holdForRepaint();
        return;
      }
      this.#flushNow();
      return;
    }

    this.#chunks.push(chunk);
    this.#totalBytes += chunk.length;
    this.#updateSyncHold(chunk, markers);
    this.#tail = chunk.subarray(Math.max(0, chunk.length - (ESU.length - 1)));
    if (this.#totalBytes >= MAX_BUFFER_BYTES) {
      this.#flushNow();
    }
  }

  #updateSyncHold(chunk: Uint8Array, markers: FrameMarkers): void {
    const holdEnd = trailingHoldEnd(markers);
    if (holdEnd !== -1) {
      this.#syncHoldPending = !hasVisibleContentAfter(chunk, holdEnd);
    } else if (
      this.#syncHoldPending &&
      (markers.showCursorEnd > markers.hideCursorEnd || hasVisibleContentAfter(chunk, 0))
    ) {
      this.#syncHoldPending = false;
    }
  }

  #queueFrame(chunk: Uint8Array, markers: FrameMarkers): void {
    this.#chunks.push(chunk);
    this.#totalBytes += chunk.length;

    if (this.#totalBytes >= MAX_BUFFER_BYTES) {
      this.#flushNow();
      return;
    }

    const holdEnd = trailingHoldEnd(markers);
    if (holdEnd !== -1) {
      if (hasVisibleContentAfter(chunk, holdEnd)) {
        this.#resumeNormalFlush();
      } else {
        this.#holdForRepaint();
      }
      return;
    }

    if (this.#awaitingRepaint) {
      if (markers.showCursorEnd > markers.hideCursorEnd || hasVisibleContentAfter(chunk, 0)) {
        this.#resumeNormalFlush();
      }
      return;
    }

    this.#scheduleFrameFlush();
  }

  /**
   * WORKAROUND(Windows ConPTY / conhost.exe): Cancels any pending rAF and holds trailing ESC[2J/3J +
   * non-printing sweeps for up to CLEAR_REPAINT_HOLD_MS so the clear and ConPTY's delayed VtEngine repaint
   * flush into xterm.js as a single atomic write (preventing black flashes and ESC[3J scroll-area collapse).
   */
  #holdForRepaint(): void {
    if (this.#rafId !== null) {
      globalThis.cancelAnimationFrame(this.#rafId);
      this.#rafId = null;
    }
    this.#awaitingRepaint = true;
    if (this.#timer !== null) return;
    this.#timer = setTimeout(() => {
      this.#timer = null;
      this.#flushNow();
    }, CLEAR_REPAINT_HOLD_MS);
  }

  #resumeNormalFlush(): void {
    if (this.#awaitingRepaint) {
      this.#awaitingRepaint = false;
      this.#clearScheduled();
    }
    this.#scheduleFrameFlush();
  }

  #scheduleFrameFlush(): void {
    if (this.#rafId !== null || this.#timer !== null) return;
    if (canUseAnimationFrame()) {
      this.#rafId = globalThis.requestAnimationFrame(() => {
        this.#rafId = null;
        this.#flushNow();
      });
    } else {
      this.#timer = setTimeout(() => {
        this.#timer = null;
        this.#flushNow();
      }, FALLBACK_FRAME_MS);
    }
  }

  #startSync(initial: Uint8Array): void {
    this.#clearScheduled();
    this.#syncActive = true;
    this.#syncHoldPending = false;
    this.#awaitingRepaint = false;
    this.#chunks = [initial];
    this.#totalBytes = initial.length;
    this.#updateSyncHold(initial, scanFrameMarkers(initial));
    this.#tail = initial.subarray(Math.max(0, initial.length - (ESU.length - 1)));
    this.#timer = setTimeout(() => {
      this.#timer = null;
      this.#flushNow();
    }, SAFETY_FLUSH_MS);
  }

  #flushNow(): void {
    this.#clearScheduled();
    if (this.#chunks.length === 0) {
      this.#syncActive = false;
      this.#syncHoldPending = false;
      this.#awaitingRepaint = false;
      return;
    }
    const merged = concatChunks(this.#chunks, this.#totalBytes);
    this.#syncActive = false;
    this.#syncHoldPending = false;
    this.#awaitingRepaint = false;
    this.#chunks = [];
    this.#totalBytes = 0;
    this.#tail = new Uint8Array(0);
    if (merged.length > 0) this.#onFlush(merged);
  }

  /** Finds an End Synchronized Update that straddles the previous chunk's tail and this chunk's head. */
  #findSplitEsuEnd(chunk: Uint8Array): number {
    if (this.#tail.length === 0) return -1;
    const headLen = Math.min(chunk.length, ESU.length - 1);
    const bridge = new Uint8Array(this.#tail.length + headLen);
    bridge.set(this.#tail, 0);
    bridge.set(chunk.subarray(0, headLen), this.#tail.length);
    const bridged = lastIndexOfSeq(bridge, ESU);
    if (bridged === -1) return -1;
    return bridged + ESU.length - this.#tail.length;
  }

  #clearScheduled(): void {
    if (this.#timer !== null) {
      clearTimeout(this.#timer);
      this.#timer = null;
    }
    if (this.#rafId !== null) {
      globalThis.cancelAnimationFrame(this.#rafId);
      this.#rafId = null;
    }
  }
}
