<script lang="ts">
  import { Icon } from 'veil-ui';
  import { attachReplyImage, collectReplyImages, useWorkbench, type ReplyImage, type SessionView } from '$core';

  let { session }: { session: SessionView } = $props();
  const store = useWorkbench();
  const id = $derived(session.id);
  const ready = $derived(session.status === 'idle' && (session.transcript_path !== null || session.native_session_id !== null));
  const activity = $derived(session.last_activity_at);
  let images = $state.raw<readonly ReplyImage[]>([]);
  let collapsed = $state(false);

  $effect(() => {
    if (!ready) {
      images = [];
      return;
    }
    const sessionId = id;
    void activity;
    let cancelled = false;
    // Wait for the CLI to flush the final message after its idle signal. No polling.
    const timer = setTimeout(() => {
      void store.api.replyImages(sessionId).then((blocks) => {
        if (!cancelled) images = collectReplyImages(blocks);
      }).catch(() => {
        // A missing transcript must not interrupt the terminal.
        if (!cancelled) images = [];
      });
    }, 900);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  });
</script>

{#if images.length > 0}
  <section class="reply-images" aria-label="Images in latest reply">
    <button class="toggle" type="button" aria-expanded={!collapsed} onclick={() => (collapsed = !collapsed)}>
      <Icon name={collapsed ? 'chevron-up' : 'chevron-down'} />
      {images.length} {images.length === 1 ? 'image' : 'images'}
    </button>
    {#if !collapsed}
      <div class="tiles">
        {#each images as image (image.path)}
          <button
            class="tile"
            type="button"
            title={image.path}
            aria-label={`Open image · ${image.label}`}
            {@attach (node) => attachReplyImage(node, store, id, image.path)}
          >
            <span>{image.label}</span>
          </button>
        {/each}
      </div>
    {/if}
  </section>
{/if}

<style>
  .reply-images,
  .tiles,
  .toggle,
  .tile {
    display: flex;
    align-items: center;
    gap: var(--vl-space-2);
  }
  .reply-images {
    min-width: 0;
    padding: var(--vl-space-2) var(--vl-space-3);
    background: var(--vl-ground);
    border-top: var(--vl-line-width) solid var(--vl-line);
  }
  .tiles {
    flex: 1;
    min-width: 0;
    overflow-x: auto;
    scrollbar-width: thin;
  }
  .toggle,
  .tile {
    flex: none;
    font: var(--vl-type-meta);
    border-radius: var(--vl-radius-sm);
    color: var(--vl-ink-2);
    background: transparent;
    padding: var(--vl-space-1);
    cursor: pointer;
  }
  .toggle {
    border: none;
  }
  .tile {
    container-type: inline-size;
    flex: 0 1 192px;
    min-width: min(80px, 100%);
    justify-content: center;
    border: var(--vl-line-width) solid var(--vl-line);
    background: var(--vl-sunken);
    cursor: zoom-in;
    text-align: start;
  }
  .toggle:hover,
  .tile:hover,
  .tile:focus-visible {
    background: var(--vl-hover);
    color: var(--vl-ink);
    border-color: var(--vl-accent-ink);
  }
  .tile:focus-visible {
    outline-offset: -2px;
  }
  .tile :global(img) {
    width: 68px;
    height: 48px;
    flex: none;
    object-fit: contain;
  }
  .tile span {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
    overflow-wrap: anywhere;
  }
  @container (max-width: 146px) {
    .tile span {
      display: none;
    }
    .tile:global([data-unavailable]) span {
      display: -webkit-box;
    }
  }
  .tile:global([data-unavailable]) {
    cursor: pointer;
    min-height: 58px;
    padding-inline: var(--vl-space-2);
  }
  .tile:global([data-unavailable]) span::before {
    content: 'Open · ';
    color: var(--vl-accent-ink);
  }
</style>
