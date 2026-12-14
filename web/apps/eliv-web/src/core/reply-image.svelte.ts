/* oxlint-disable typescript/prefer-readonly-parameter-types -- binds mutable DOM elements to live workbench state */
import type { WorkbenchStore } from './store.svelte';

/** Load only through scoped preview. Approving an out-of-project path takes an explicit click. */
export function attachReplyImage(
  button: HTMLButtonElement,
  store: WorkbenchStore,
  sessionId: string,
  path: string,
): () => void {
  const controller = new AbortController();
  const image = createImage(button, path, controller.signal);
  const src = store.api.previewRawUrl(path, sessionId);
  let retry = false;
  const open = (event: MouseEvent): void => {
    event.preventDefault();
    event.stopPropagation();
    retry = image.hidden === true;
    store.openPreviewFile(path, { sessionId, source: 'terminal_link' });
  };
  $effect(() => {
    // The panel has finished resolving the user's click. Retry that image alone.
    void store.previewJumpSeq;
    if (retry) {
      retry = false;
      image.src = src;
    }
  });
  button.addEventListener('click', open, { signal: controller.signal });
  button.prepend(image);
  image.src = src;
  return () => {
    controller.abort();
    image.remove();
  };
}

function createImage(button: HTMLButtonElement, path: string, signal: AbortSignal): HTMLImageElement {
  const image = document.createElement('img');
  image.alt = '';
  image.loading = 'lazy';
  image.decoding = 'async';

  image.addEventListener(
    'error',
    () => {
      image.hidden = true;
      button.dataset['unavailable'] = '';
      button.title = `Open in preview · ${path}`;
    },
    { signal },
  );
  image.addEventListener(
    'load',
    () => {
      image.hidden = false;
      delete button.dataset['unavailable'];
      button.title = `${button.textContent} · ${path}`;
    },
    { signal },
  );
  return image;
}
