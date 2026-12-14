<script lang="ts">
  import { replyImage, useWorkbench } from '$core';
  import { attachReplyImage } from './reply-image.svelte';
  import { renderMarkdown } from './markdown';

  let { text, sessionId, note = false }: { text: string; sessionId: string; note?: boolean } = $props();
  const store = useWorkbench();
  const html = $derived(renderMarkdown(text));

  function images(node: HTMLElement): () => void {
    // Rebind when Svelte replaces the sanitized markup, including after pagination.
    const cleanup: (() => void)[] = [];
    if (html.includes('data-eliv-image')) {
      for (const button of node.querySelectorAll<HTMLButtonElement>('button.eliv-tr-image[data-eliv-image]')) {
        const image = replyImage(button.dataset['elivImage'] ?? '', button.textContent);
        if (image !== null) cleanup.push(attachReplyImage(button, store, sessionId, image.path));
      }
    }
    return () => {
      for (const detach of cleanup) detach();
    };
  }
</script>

<div class="eliv-prose" class:eliv-tr-md={!note} class:eliv-tr-work-note={note} {@attach images}>{@html html}</div>

<style>
  .eliv-prose :global(.eliv-tr-image) {
    display: inline-flex;
    flex-direction: column;
    vertical-align: middle;
    width: min(100%, 560px);
    max-width: 100%;
    gap: var(--vl-space-2);
    padding: var(--vl-space-2);
    margin-block: var(--vl-space-1);
    background: var(--vl-sunken);
    border: var(--vl-line-width) solid var(--vl-line);
    border-radius: var(--vl-radius);
    color: var(--vl-ink-2);
    font: var(--vl-type-meta);
    overflow-wrap: anywhere;
    text-align: start;
    cursor: zoom-in;
  }
  .eliv-prose :global(.eliv-tr-image:hover),
  .eliv-prose :global(.eliv-tr-image:focus-visible) {
    border-color: var(--vl-accent-ink);
    color: var(--vl-ink);
  }
  .eliv-prose :global(.eliv-tr-image img) {
    width: 100%;
    height: clamp(220px, 42vh, 460px);
    object-fit: scale-down;
  }
  .eliv-prose :global(.eliv-tr-image[data-unavailable]) {
    width: auto;
    cursor: pointer;
  }
  .eliv-prose :global(.eliv-tr-image[data-unavailable] span::before) {
    content: 'Open image · ';
    color: var(--vl-accent-ink);
  }
</style>
