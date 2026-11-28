<script lang="ts">
  import type { Snippet } from 'svelte';
  import './status.css';

  let {
    tone = 'neutral',
    live = false,
    tinted = false,
    children,
  }: {
    /** unknown: not checked, a state of its own. Only warn and fail, the states that need the user, carry a tint. */
    tone?: 'neutral' | 'ok' | 'warn' | 'fail' | 'info' | 'unknown';
    /** The state is changing now: the square pulses. */
    live?: boolean;
    /** A tinted ground for a state that must stand out on its own; lists and tables use the plain mark. */
    tinted?: boolean;
    children: Snippet;
  } = $props();
</script>

<span class="vl-status" data-tone={tone} data-live={live ? '' : undefined} data-tinted={tinted ? '' : undefined}
  >{@render children()}</span
>
