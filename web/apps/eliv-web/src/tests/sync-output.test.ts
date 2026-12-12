/* oxlint-disable typescript/prefer-readonly-parameter-types -- Uint8Array callbacks in SyncOutputBuffer tests */
import { describe, expect, it, vi } from 'vitest';
import { SyncOutputBuffer } from '$core';

const enc = new TextEncoder();
const dec = new TextDecoder();

function createBuffer(): { readonly sync: SyncOutputBuffer; readonly flushed: string[] } {
  const flushed: string[] = [];
  const sync = new SyncOutputBuffer((data) => {
    flushed.push(dec.decode(data));
  });
  return { sync, flushed };
}

function withFakeTimers(fn: () => void): void {
  vi.useFakeTimers();
  try {
    fn();
  } finally {
    vi.useRealTimers();
  }
}

describe('SyncOutputBuffer', () => {
  it('flushes small keystroke echoes immediately with zero buffering delay', () => {
    const { sync, flushed } = createBuffer();
    sync.push(enc.encode('a'));
    expect(flushed).toEqual(['a']);
  });

  it('coalesces multi-chunk large bursts into a single atomic write', () => {
    withFakeTimers(() => {
      const flushed: Uint8Array[] = [];
      const sync = new SyncOutputBuffer((data) => {
        flushed.push(data);
      });
      sync.push(new Uint8Array(128).fill(65));
      vi.advanceTimersByTime(1);
      sync.push(new Uint8Array(128).fill(66));
      expect(flushed).toHaveLength(0);
      vi.advanceTimersByTime(16);
      expect(flushed).toHaveLength(1);
      expect(flushed[0]?.length).toBe(256);
    });
  });

  it('holds DEC 2026 synchronized frames until ESU arrives', () => {
    const { sync, flushed } = createBuffer();
    sync.push(enc.encode('\u001B[?2026hframe-part-1-'));
    expect(flushed).toEqual([]);
    sync.push(enc.encode('frame-part-2\u001B[?2026l'));
    expect(flushed).toEqual(['\u001B[?2026hframe-part-1-frame-part-2\u001B[?2026l']);
  });
});

describe('SyncOutputBuffer screen-clear coalescing', () => {
  it('holds ConPTY split ESC[2J/3J + blank sweep + mode init until repaint arrives', () => {
    withFakeTimers(() => {
      const { sync, flushed } = createBuffer();
      const clearBurst = [
        '\u001B[2J\u001B[3J',
        '\u001B[H\u001B[K\r\n\u001B[K\r\n\u001B[K',
        '\u001B[>4;2m\u001B[=5;1u\u001B[?u\u001B[2J',
      ];
      for (const chunk of clearBurst) sync.push(enc.encode(chunk));
      vi.advanceTimersByTime(22);
      expect(flushed).toEqual([]);
      sync.push(enc.encode('\u001B[HRepainted UI frame'));
      vi.advanceTimersByTime(16);
      expect(flushed).toHaveLength(1);
      expect(flushed[0]).toContain('\u001B[2J\u001B[3J');
      expect(flushed[0]).toContain('Repainted UI frame');
    });
  });

  it('holds ConPTY empty BSU+ESC[2J+ESU frame until the 16ms VtEngine paint arrives', () => {
    withFakeTimers(() => {
      const { sync, flushed } = createBuffer();
      sync.push(enc.encode('\u001B[?2026h\u001B[2J\u001B[?2026l'));
      vi.advanceTimersByTime(16);
      expect(flushed).toEqual([]);
      sync.push(enc.encode('\u001B[?25l\u001B[HNew resized frame'));
      vi.advanceTimersByTime(16);
      expect(flushed).toHaveLength(1);
      expect(flushed[0]).toContain('New resized frame');
    });
  });

  it('flushes standalone clear screen after the repaint grace window when nothing follows', () => {
    withFakeTimers(() => {
      const { sync, flushed } = createBuffer();
      sync.push(enc.encode('\u001B[2J'));
      vi.advanceTimersByTime(30);
      expect(flushed).toEqual([]);
      vi.advanceTimersByTime(35);
      expect(flushed).toEqual(['\u001B[2J']);
    });
  });
});

function pushAll(sync: SyncOutputBuffer, chunks: readonly string[]): void {
  for (const chunk of chunks) sync.push(enc.encode(chunk));
}

describe('SyncOutputBuffer cursor-hide coalescing', () => {
  it('holds ConPTY split BSU+?25l+ESU and intervening empty sync pairs until repaint and ?25h arrive', () => {
    withFakeTimers(() => {
      const { sync, flushed } = createBuffer();
      pushAll(sync, ['\u001B[?2026h\u001B[?25l', '\u001B[?2026l']);
      vi.advanceTimersByTime(13);
      pushAll(sync, ['\u001B[?2026h', '\u001B[?2026l']);
      expect(flushed).toEqual([]);
      vi.advanceTimersByTime(10);
      sync.push(enc.encode('\u001B[30;3HWorking\u001B[33;3H\u001B[?25h'));
      vi.advanceTimersByTime(16);
      expect(flushed).toHaveLength(1);
      expect(flushed[0]).toContain('\u001B[?25l');
      expect(flushed[0]).toContain('Working');
      expect(flushed[0]).toContain('\u001B[?25h');
    });
  });

  it('holds standalone ?25l for cursor-only restores and still hides after the grace window', () => {
    withFakeTimers(() => {
      const { sync, flushed } = createBuffer();
      sync.push(enc.encode('\u001B[?25l'));
      expect(flushed).toEqual([]);
      vi.advanceTimersByTime(20);
      sync.push(enc.encode('\u001B[33;3H\u001B[?25h'));
      vi.advanceTimersByTime(16);
      expect(flushed).toEqual(['\u001B[?25l\u001B[33;3H\u001B[?25h']);

      sync.push(enc.encode('\u001B[?25l'));
      vi.advanceTimersByTime(30);
      expect(flushed).toHaveLength(1);
      vi.advanceTimersByTime(35);
      expect(flushed).toHaveLength(2);
      expect(flushed[1]).toBe('\u001B[?25l');
    });
  });
});
