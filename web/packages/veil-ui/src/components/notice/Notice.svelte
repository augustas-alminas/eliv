<script lang="ts">
  import type { Snippet } from 'svelte';
  import { Icon } from '../icon';
  import { noticeRole, type NoticeTone } from './role';
  import './notice.css';

  let {
    tone = 'info',
    title,
    announce = true,
    ondismiss,
    children,
    actions,
  }: {
    tone?: NoticeTone;
    title: string;
    /** Whether a screen reader is told of it as it appears; false for one that was already there when the view
     * opened, so a visit does not repeat it. */
    announce?: boolean;
    /** A notice the user can put away; one that must be acted on has no dismiss. */
    ondismiss?: () => void;
    children?: Snippet;
    actions?: Snippet;
  } = $props();

  const glyph = { info: 'info', ok: 'circle-check', warn: 'alert', fail: 'circle-x' } as const;
</script>

<div class="vl-notice" data-tone={tone} role={noticeRole(tone, announce)}>
  <Icon name={glyph[tone]} />
  <div class="vl-notice-content">
    <div class="vl-notice-title">{title}</div>
    {#if children !== undefined}<div class="vl-notice-body">{@render children()}</div>{/if}
    {#if actions !== undefined}<div class="vl-notice-actions">{@render actions()}</div>{/if}
  </div>
  {#if ondismiss !== undefined}
    <button class="vl-notice-dismiss" type="button" aria-label="Dismiss" onclick={ondismiss}><Icon name="x" /></button>
  {/if}
</div>
