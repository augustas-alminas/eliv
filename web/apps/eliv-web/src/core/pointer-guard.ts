/* oxlint-disable prefer-readonly-parameter-types -- listens on the live window and writes the root's dataset */

/** The `<html>` data attribute set while a pointer button is held on the page itself. */
export const POINTER_HELD_ATTR = 'pointerHeld';

interface DatasetRoot {
  readonly dataset: Record<string, string | undefined>;
}

/**
 * Marks the root (`data-pointer-held`) while a pointer button is held down on the page itself, so CSS can stop
 * embedded iframes (the sandboxed HTML preview) from swallowing a drag that crosses them. Without it a pane resize
 * or a terminal text selection stalls over the iframe, and a button released there never reaches the page, leaving
 * the drag stuck. A press that starts inside an iframe never reaches this window, so the iframe's own drags work.
 *
 * Self-healing: any move with no button held clears the mark, as do pointerup, pointercancel and window blur.
 */
export function trackPointerHeld(win: EventTarget, root: DatasetRoot): () => void {
  const hold = (): void => {
    root.dataset[POINTER_HELD_ATTR] = '';
  };
  const release = (): void => {
    if (root.dataset[POINTER_HELD_ATTR] !== undefined) delete root.dataset[POINTER_HELD_ATTR];
  };
  const onMove = (event: Event): void => {
    if ('buttons' in event && event.buttons === 0) release();
  };
  const options = { capture: true, passive: true } as const;
  win.addEventListener('pointerdown', hold, options);
  win.addEventListener('pointerup', release, options);
  win.addEventListener('pointercancel', release, options);
  win.addEventListener('pointermove', onMove, options);
  win.addEventListener('blur', release);
  return () => {
    win.removeEventListener('pointerdown', hold, options);
    win.removeEventListener('pointerup', release, options);
    win.removeEventListener('pointercancel', release, options);
    win.removeEventListener('pointermove', onMove, options);
    win.removeEventListener('blur', release);
    release();
  };
}
