/* oxlint-disable prefer-readonly-parameter-types -- drives mutable test doubles */
import { describe, expect, it } from 'vitest';
import { POINTER_HELD_ATTR, startDragWidth, trackPointerHeld } from '$core';

function pointer(type: string, init: { readonly clientX?: number; readonly buttons?: number } = {}): Event {
  return Object.assign(new Event(type), init);
}

class FakeHandle extends EventTarget {
  captured: number | null = null;
  failCapture = false;

  setPointerCapture(id: number): void {
    if (this.failCapture) throw new Error('pointer gone');
    this.captured = id;
  }

  hasPointerCapture(id: number): boolean {
    return this.captured === id;
  }

  releasePointerCapture(id: number): void {
    if (this.captured === id) this.captured = null;
  }
}

describe('trackPointerHeld', () => {
  it('marks the root while a button is held and clears it on release, cancel or blur', () => {
    const win = new EventTarget();
    const root = { dataset: {} as Record<string, string | undefined> };
    const stop = trackPointerHeld(win, root);
    for (const end of ['pointerup', 'pointercancel', 'blur']) {
      win.dispatchEvent(pointer('pointerdown', { buttons: 1 }));
      expect(root.dataset[POINTER_HELD_ATTR]).toBe('');
      win.dispatchEvent(pointer(end));
      expect(root.dataset[POINTER_HELD_ATTR]).toBeUndefined();
    }
    stop();
  });

  it('heals itself when a move arrives with no button held', () => {
    const win = new EventTarget();
    const root = { dataset: {} as Record<string, string | undefined> };
    const stop = trackPointerHeld(win, root);
    win.dispatchEvent(pointer('pointerdown', { buttons: 1 }));
    win.dispatchEvent(pointer('pointermove', { buttons: 1 }));
    expect(root.dataset[POINTER_HELD_ATTR]).toBe('');
    win.dispatchEvent(pointer('pointermove', { buttons: 0 }));
    expect(root.dataset[POINTER_HELD_ATTR]).toBeUndefined();
    stop();
  });

  it('stops listening and clears the mark when disposed', () => {
    const win = new EventTarget();
    const root = { dataset: {} as Record<string, string | undefined> };
    const stop = trackPointerHeld(win, root);
    win.dispatchEvent(pointer('pointerdown', { buttons: 1 }));
    stop();
    expect(root.dataset[POINTER_HELD_ATTR]).toBeUndefined();
    win.dispatchEvent(pointer('pointerdown', { buttons: 1 }));
    expect(root.dataset[POINTER_HELD_ATTR]).toBeUndefined();
  });
});

function drag(handle: FakeHandle, direction: 1 | -1 = 1) {
  const win = new EventTarget();
  const widths: number[] = [];
  let done = 0;
  startDragWidth(
    { clientX: 100, pointerId: 7, currentTarget: handle },
    300,
    direction,
    { min: 200, max: 400 },
    (w) => {
      widths.push(w);
    },
    'eliv.test',
    () => {
      done += 1;
    },
    win,
  );
  return { win, widths, done: () => done };
}

describe('startDragWidth', () => {
  it('captures the pointer and follows moves within bounds, in either direction', () => {
    const handle = new FakeHandle();
    const { win, widths } = drag(handle);
    expect(handle.captured).toBe(7);
    win.dispatchEvent(pointer('pointermove', { clientX: 150 }));
    win.dispatchEvent(pointer('pointermove', { clientX: 900 }));
    expect(widths).toEqual([350, 400]);

    const back = drag(new FakeHandle(), -1);
    back.win.dispatchEvent(pointer('pointermove', { clientX: 150 }));
    expect(back.widths).toEqual([250]);
  });

  it.each(['pointerup', 'pointercancel', 'blur'])('ends once on %s and ignores later moves', (end) => {
    const handle = new FakeHandle();
    const { win, widths, done } = drag(handle);
    win.dispatchEvent(pointer(end));
    win.dispatchEvent(pointer('pointerup'));
    win.dispatchEvent(pointer('pointermove', { clientX: 150 }));
    expect(done()).toBe(1);
    expect(widths).toEqual([]);
    expect(handle.captured).toBeNull();
  });

  it('ends when the handle loses its capture', () => {
    const handle = new FakeHandle();
    const { win, done } = drag(handle);
    handle.dispatchEvent(pointer('lostpointercapture'));
    win.dispatchEvent(pointer('pointerup'));
    expect(done()).toBe(1);
  });

  it('still tracks and ends when capturing fails', () => {
    const handle = new FakeHandle();
    handle.failCapture = true;
    const { win, widths, done } = drag(handle);
    win.dispatchEvent(pointer('pointermove', { clientX: 120 }));
    win.dispatchEvent(pointer('pointerup'));
    expect(widths).toEqual([320]);
    expect(done()).toBe(1);
  });
});
