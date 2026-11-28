<script lang="ts">
  import type { Snippet } from 'svelte';
  import './page-head.css';

  let {
    title,
    mono = false,
    desc,
    meta,
    actions,
  }: {
    title: string;
    /** The title is an identifier: a session id, a repository path. */
    mono?: boolean;
    /** One or two plain sentences: what this page is for. */
    desc?: string;
    /** States and figures that describe the whole page: Status, Chip. */
    meta?: Snippet;
    /** The page's acts; at most one primary. */
    actions?: Snippet;
  } = $props();
</script>

<div class="vl-page-head">
  <div class="vl-page-head-main">
    <h1 class="vl-page-title">{#if mono}<code class="vl-page-title-code">{title}</code>{:else}{title}{/if}</h1>
    {#if desc !== undefined}<p class="vl-page-desc">{desc}</p>{/if}
    {#if meta !== undefined}<div class="vl-page-meta">{@render meta()}</div>{/if}
  </div>
  {#if actions !== undefined}<div class="vl-page-actions">{@render actions()}</div>{/if}
</div>
