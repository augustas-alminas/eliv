<script lang="ts">
  import { renderPreviewMarkdown, resolveRelativeLink } from './markdown-preview';
  import { renderMermaidBlocks } from './mermaid-render';

  let {
    content,
    filePath,
    onOpenFile,
  }: {
    content: string;
    filePath: string;
    onOpenFile: (path: string, line: number | null, baseFile?: string) => void;
  } = $props();

  let host = $state<HTMLElement>();
  let themeEpoch = $state(0);

  const html = $derived(renderPreviewMarkdown(content));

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

  $effect(() => {
    const el = host;
    void html;
    void themeEpoch;
    if (el === undefined) return;
    const ctrl = new AbortController();
    void renderMermaidBlocks(el, ctrl.signal);
    return () => ctrl.abort();
  });

  $effect(() => {
    const el = host;
    if (el === undefined) return;
    const handleClick = (event: MouseEvent): void => {
      const target = event.target;
      if (!(target instanceof Element)) return;
      const anchor = target.closest<HTMLAnchorElement>('a[data-eliv-link]');
      if (anchor === null) return;
      event.preventDefault();
      const rawHref = anchor.dataset['elivLink'];
      if (rawHref === undefined) return;
      const resolved = resolveRelativeLink(filePath, rawHref);
      if (resolved !== null) onOpenFile(resolved.path, resolved.line, resolved.baseFile);
    };
    el.addEventListener('click', handleClick);
    return () => el.removeEventListener('click', handleClick);
  });
</script>

<div class="eliv-pv-md-scroll">
  <article class="eliv-prose eliv-pv-md" bind:this={host}>
    {@html html}
  </article>
</div>
