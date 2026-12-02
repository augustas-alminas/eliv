/* oxlint-disable prefer-readonly-parameter-types -- drives mutable DOM-like test doubles */
import { describe, expect, it } from 'vitest';
import {
  attachTerminalFileDrop,
  DESKTOP_FILE_DROP_EVENT,
  dropIndicatorLabel,
  formatDroppedPath,
  formatDroppedPaths,
  installBrowserFileDropGuard,
  isElementDropTarget,
  parseDesktopFileDropEvent,
  toClientPoint,
  type DropRect,
  type DropTargetSurface,
} from '$core';

function fileDropEvent(detail: unknown): Event {
  return Object.assign(new Event(DESKTOP_FILE_DROP_EVENT), { detail });
}

interface FakeSurface extends DropTargetSurface {
  readonly child: object;
}

function makeSurface(rect: DropRect): FakeSurface {
  const child = {};
  const surface: FakeSurface = {
    child,
    getBoundingClientRect: () => rect,
    contains: (node) => node === surface || node === child,
  };
  return surface;
}

function makeDragEvent(
  type: 'dragover' | 'drop',
  types: readonly string[],
): { readonly event: Event; readonly transfer: { readonly types: readonly string[]; dropEffect: string } } {
  const transfer = { types, dropEffect: 'copy' };
  const event = Object.assign(new Event(type, { cancelable: true }), { dataTransfer: transfer });
  return { event, transfer };
}

function bindSlot(
  win: EventTarget,
  slot: FakeSurface,
  hitAt: (x: number, y: number) => unknown,
  dpr = 1,
): { readonly drops: string[]; readonly hovers: number[]; readonly stop: () => void } {
  const drops: string[] = [];
  const hovers: number[] = [];
  const stop = attachTerminalFileDrop(
    win,
    slot,
    (text) => {
      drops.push(text);
    },
    (count) => {
      hovers.push(count);
    },
    { getDevicePixelRatio: () => dpr, elementFromPoint: hitAt },
  );
  return { drops, hovers, stop };
}

describe('formatDroppedPath & formatDroppedPaths', () => {
  it('leaves clean Windows and POSIX paths unquoted', () => {
    expect(formatDroppedPath('C:\\Users\\alice\\Pictures\\shot_2026-12-02.png')).toBe(
      'C:\\Users\\alice\\Pictures\\shot_2026-12-02.png',
    );
    expect(formatDroppedPath('C:\\Users\\Jānis\\Desktop\\foto.png')).toBe('C:\\Users\\Jānis\\Desktop\\foto.png');
    expect(formatDroppedPath('C:\\PROGRA~1\\tool\\run.exe')).toBe('C:\\PROGRA~1\\tool\\run.exe');
    expect(formatDroppedPath('C:\\')).toBe('C:\\');
    expect(formatDroppedPath('\\\\server\\share\\shot.png')).toBe('\\\\server\\share\\shot.png');
    expect(formatDroppedPath('/Users/alice/Desktop/shot.png')).toBe('/Users/alice/Desktop/shot.png');
  });

  it('quotes Windows paths containing whitespace or shell metacharacters and normalizes verbatim prefixes', () => {
    expect(formatDroppedPath('C:\\Users\\alice\\My Pictures\\Screenshot 2026.png')).toBe(
      '"C:\\Users\\alice\\My Pictures\\Screenshot 2026.png"',
    );
    expect(formatDroppedPath('C:\\Downloads\\image(1).png')).toBe('"C:\\Downloads\\image(1).png"');
    expect(formatDroppedPath("C:\\tmp\\it's&here.png")).toBe('"C:\\tmp\\it\'s&here.png"');
    expect(formatDroppedPath('C:\\My Folder\\')).toBe('"C:\\My Folder"');
    expect(formatDroppedPath('\\\\?\\C:\\Users\\alice\\shot.png')).toBe('C:\\Users\\alice\\shot.png');
    expect(formatDroppedPath('\\\\?\\UNC\\server\\share\\my shot.png')).toBe('"\\\\server\\share\\my shot.png"');
  });

  it('single-quotes POSIX paths with spaces, quotes, shell metacharacters, or leading tilde', () => {
    expect(formatDroppedPath('/tmp/my shot (1).png')).toBe("'/tmp/my shot (1).png'");
    expect(formatDroppedPath("/tmp/it's here.png")).toBe("'/tmp/it'\\''s here.png'");
    expect(formatDroppedPath('~/shot.png')).toBe("'~/shot.png'");
  });

  it('strips control characters and joins multiple dropped paths with spaces', () => {
    expect(formatDroppedPath('C:\\tmp\\bad\r\n\u001B[201~shot.png')).toBe('"C:\\tmp\\bad[201~shot.png"');
    expect(formatDroppedPaths(['C:\\a.png', '\r\n', 'C:\\My Folder\\b 2.png'])).toBe(
      'C:\\a.png "C:\\My Folder\\b 2.png"',
    );
  });
});

describe('parseDesktopFileDropEvent & coordinates', () => {
  it('parses valid desktop drag-drop events and rejects malformed payloads', () => {
    expect(
      parseDesktopFileDropEvent({ kind: 'enter', paths: ['C:\\a.png'], x: 150, y: 300, scaleFactor: 1.5 }),
    ).toEqual({ kind: 'enter', paths: ['C:\\a.png'], x: 150, y: 300, scaleFactor: 1.5 });
    expect(parseDesktopFileDropEvent({ kind: 'over', x: 10, y: 20, scaleFactor: 1 })).toEqual({
      kind: 'over',
      x: 10,
      y: 20,
      scaleFactor: 1,
    });
    expect(parseDesktopFileDropEvent({ kind: 'leave' })).toEqual({ kind: 'leave' });
    expect(parseDesktopFileDropEvent({ kind: 'enter', paths: [], x: 10, y: 20, scaleFactor: 1 })).toBeNull();
    expect(parseDesktopFileDropEvent({ kind: 'drop', paths: [123], x: 10, y: 20, scaleFactor: 1 })).toBeNull();
    expect(parseDesktopFileDropEvent({ kind: 'over', x: 10, y: 20, scaleFactor: 0 })).toBeNull();
    expect(parseDesktopFileDropEvent({ kind: 'unknown' })).toBeNull();
  });

  it('converts physical coordinates using devicePixelRatio with scaleFactor fallback', () => {
    expect(toClientPoint(300, 150, 1.5, 1.5)).toEqual({ x: 200, y: 100 });
    expect(toClientPoint(375, 187.5, 1.5, 1.875)).toEqual({ x: 200, y: 100 });
    expect(toClientPoint(300, 150, 1.5, Number.NaN)).toEqual({ x: 200, y: 100 });
    expect(toClientPoint(300, 150, 0, 0)).toEqual({ x: 300, y: 150 });
  });

  it('rejects occluded targets even when the pointer sits inside the rect', () => {
    const slot = makeSurface({ left: 100, top: 50, right: 500, bottom: 400 });
    expect(isElementDropTarget(slot, { x: 200, y: 200 }, slot.child)).toBe(true);
    expect(isElementDropTarget(slot, { x: 200, y: 200 }, {})).toBe(false);
    expect(isElementDropTarget(slot, { x: 20, y: 200 }, slot.child)).toBe(false);
  });

  it('formats singular and plural drop indicator labels', () => {
    expect(dropIndicatorLabel(1)).toBe('Paste path to file');
    expect(dropIndicatorLabel(3)).toBe('Paste paths to 3 files');
  });
});

describe('attachTerminalFileDrop', () => {
  it('tracks hover across multiple terminals and delivers drop only to the hovered terminal', () => {
    const win = new EventTarget();
    const mainSlot = makeSurface({ left: 0, top: 0, right: 400, bottom: 400 });
    const sideSlot = makeSurface({ left: 400, top: 0, right: 800, bottom: 400 });
    const rail = {};
    const hitAt = (x: number): unknown => (x < 400 ? (x < 50 ? rail : mainSlot.child) : sideSlot.child);
    const main = bindSlot(win, mainSlot, hitAt, 2);
    const side = bindSlot(win, sideSlot, hitAt, 2);
    const paths = ['C:\\a.png', 'C:\\b 2.png'];

    win.dispatchEvent(fileDropEvent({ kind: 'enter', paths, x: 40, y: 100, scaleFactor: 2 }));
    win.dispatchEvent(fileDropEvent({ kind: 'over', x: 300, y: 100, scaleFactor: 2 }));
    win.dispatchEvent(fileDropEvent({ kind: 'over', x: 1000, y: 100, scaleFactor: 2 }));
    win.dispatchEvent(fileDropEvent({ kind: 'drop', paths, x: 1000, y: 100, scaleFactor: 2 }));

    expect(main.hovers).toEqual([2, 0]);
    expect(side.hovers).toEqual([2, 0]);
    expect(main.drops).toEqual([]);
    expect(side.drops).toEqual(['C:\\a.png "C:\\b 2.png"']);
    main.stop();
    side.stop();
  });

  it('clears hover on leave and cleanup, and tolerates over without prior enter', () => {
    const win = new EventTarget();
    const slot = makeSurface({ left: 0, top: 0, right: 300, bottom: 300 });
    const bound = bindSlot(win, slot, () => slot.child);

    win.dispatchEvent(fileDropEvent({ kind: 'over', x: 50, y: 50, scaleFactor: 1 }));
    win.dispatchEvent(fileDropEvent({ kind: 'leave' }));
    win.dispatchEvent(fileDropEvent({ kind: 'enter', paths: ['C:\\x.png'], x: 50, y: 50, scaleFactor: 1 }));
    bound.stop();
    expect(bound.hovers).toEqual([1, 0, 1, 0]);
  });
});

describe('installBrowserFileDropGuard', () => {
  it('blocks unhandled OS file dragover/drop without interfering with text drags or handled zones', () => {
    const win = new EventTarget();
    const stop = installBrowserFileDropGuard(win);

    const fileOver = makeDragEvent('dragover', ['Files']);
    win.dispatchEvent(fileOver.event);
    expect(fileOver.event.defaultPrevented).toBe(true);
    expect(fileOver.transfer.dropEffect).toBe('none');

    const fileDrop = makeDragEvent('drop', ['Files']);
    win.dispatchEvent(fileDrop.event);
    expect(fileDrop.event.defaultPrevented).toBe(true);

    const textOver = makeDragEvent('dragover', ['text/plain']);
    win.dispatchEvent(textOver.event);
    expect(textOver.event.defaultPrevented).toBe(false);
    expect(textOver.transfer.dropEffect).toBe('copy');

    const alreadyHandled = makeDragEvent('dragover', ['Files']);
    alreadyHandled.event.preventDefault();
    win.dispatchEvent(alreadyHandled.event);
    expect(alreadyHandled.transfer.dropEffect).toBe('copy');

    stop();
    const afterStop = makeDragEvent('drop', ['Files']);
    win.dispatchEvent(afterStop.event);
    expect(afterStop.event.defaultPrevented).toBe(false);
  });
});
