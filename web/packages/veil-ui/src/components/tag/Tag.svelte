<script lang="ts">
  import type { Snippet } from 'svelte';
  import './tag.css';

  let {
    face = 'mono',
    tone = 'neutral',
    children,
  }: {
    /** mono for an identifier or a version, ui for a name or a word. */
    face?: 'mono' | 'ui';
    /** Semantic or categorical tint drawn from Veil's measured tone grounds and inks. */
    tone?: 'neutral' | 'accent' | 'ok' | 'warn' | 'fail' | 'info';
    children: Snippet;
  } = $props();
</script>

<span class="vl-tag" data-face={face} data-tone={tone === 'neutral' ? undefined : tone}>{@render children()}</span>
