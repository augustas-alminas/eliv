<script lang="ts">
  import { buildSandboxedHtml, PREVIEW_INTERACT_MESSAGE } from './html-sandbox';

  let {
    content,
    title,
    reloadKey,
    oninteract,
  }: {
    content: string;
    title: string;
    reloadKey: number;
    /** The reader clicked, scrolled or typed inside the preview, which the page around it cannot see. */
    oninteract?: () => void;
  } = $props();

  let themeEpoch = $state(0);
  let frame = $state<HTMLIFrameElement>();

  $effect(() => {
    const onMessage = (event: MessageEvent): void => {
      // Only this preview's own window counts; any other frame's messages are ignored.
      if (frame === undefined || event.source !== frame.contentWindow) return;
      if (event.data === PREVIEW_INTERACT_MESSAGE) oninteract?.();
    };
    globalThis.addEventListener('message', onMessage);
    return () => globalThis.removeEventListener('message', onMessage);
  });

  $effect(() => {
    const observer = new MutationObserver(() => {
      themeEpoch += 1;
    });
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ['data-theme', 'data-register'],
    });
    return () => observer.disconnect();
  });

  const srcdoc = $derived.by(() => {
    void themeEpoch;
    return buildSandboxedHtml(content);
  });
</script>

<div class="eliv-pv-html-wrap">
  {#key reloadKey}
    <iframe
      bind:this={frame}
      class="eliv-pv-iframe"
      sandbox="allow-scripts"
      referrerpolicy="no-referrer"
      {title}
      {srcdoc}
    ></iframe>
  {/key}
</div>
