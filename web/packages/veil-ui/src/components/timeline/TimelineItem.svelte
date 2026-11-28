<script lang="ts">
  import type { Snippet } from 'svelte';
  import './timeline-item.css';

  let {
    title,
    meta,
    tone = 'neutral',
    aside,
    children,
  }: {
    title: string;
    meta?: string;
    tone?: 'neutral' | 'ok' | 'warn' | 'fail' | 'accent';
    /** A state or a tag after the title. */
    aside?: Snippet;
    children?: Snippet;
  } = $props();
</script>

<li class="vl-timeline-item" data-tone={tone}>
  <span class="vl-timeline-mark" aria-hidden="true"></span>
  <div class="vl-timeline-content">
    <div class="vl-timeline-title">{title}{#if aside !== undefined}{@render aside()}{/if}</div>
    {#if meta !== undefined}<div class="vl-timeline-meta">{meta}</div>{/if}
    {#if children !== undefined}<div class="vl-timeline-body">{@render children()}</div>{/if}
  </div>
</li>
