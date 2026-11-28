<script lang="ts">
  import type { Snippet } from 'svelte';
  import './step.css';

  let {
    title,
    state = 'todo',
    meta,
    children,
  }: {
    title: string;
    /** todo · current · done · fail · warn · skipped */
    state?: 'todo' | 'current' | 'done' | 'fail' | 'warn' | 'skipped';
    /** A time or a duration at the line's end. */
    meta?: string;
    /** What happened, or what to do. */
    children?: Snippet;
  } = $props();

  const said = {
    todo: 'To do',
    current: 'Running',
    done: 'Done',
    fail: 'Failed',
    warn: 'Warning',
    skipped: 'Skipped',
  } as const;
</script>

<li class="vl-step" data-state={state} aria-current={state === 'current' ? 'step' : undefined}>
  <span class="vl-step-glyph" aria-hidden="true"></span>
  <div class="vl-step-content">
    <div class="vl-step-title">
      <span>{title}</span>
      <span class="vl-step-meta">
        <span class="vl-step-word" data-shown={state === 'done' || state === 'todo' ? undefined : ''}>{said[state]}</span>
        {#if meta !== undefined}<span>{meta}</span>{/if}
      </span>
    </div>
    {#if children !== undefined}<div class="vl-step-body">{@render children()}</div>{/if}
  </div>
</li>
