<script lang="ts">
  import type { Snippet } from 'svelte';
  import { Icon } from '../icon';
  import './banner.css';

  let {
    tone = 'warn',
    title,
    ondismiss,
    children,
    actions,
  }: {
    tone?: 'info' | 'warn' | 'fail';
    /** The state, with when it began: "Daemon unreachable since 09:12". */
    title: string;
    /** A banner stays while its state lasts. Only a state the user may stop being told about can be put away. */
    ondismiss?: () => void;
    /** What it means for work in the app now. */
    children?: Snippet;
    /** What can be done about it: "Retry". */
    actions?: Snippet;
  } = $props();

  const glyph = { info: 'info', warn: 'alert', fail: 'circle-x' } as const;
</script>

<div class="vl-banner" data-tone={tone} role={tone === 'info' ? 'status' : 'alert'}>
  <Icon name={glyph[tone]} />
  <p class="vl-banner-text">
    <span class="vl-banner-title">{title}</span>
    {#if children !== undefined}<span class="vl-banner-body">{@render children()}</span>{/if}
  </p>
  {#if actions !== undefined}<div class="vl-banner-actions">{@render actions()}</div>{/if}
  {#if ondismiss !== undefined}
    <button class="vl-banner-dismiss" type="button" aria-label="Dismiss" onclick={ondismiss}><Icon name="x" /></button>
  {/if}
</div>
