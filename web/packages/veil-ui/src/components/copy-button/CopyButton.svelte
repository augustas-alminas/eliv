<script lang="ts">
  import { onDestroy } from 'svelte';
  import { Icon } from '../icon';
  import { CopyState } from './copy.svelte';
  import './copy-button.css';

  let {
    text,
    label,
    words = false,
  }: {
    /** What is copied, exactly. */
    text: string;
    /** What the copy is of, for the accessible name: "Copy the session ID". */
    label: string;
    /** Show "Copy" beside the icon, for a command row. */
    words?: boolean;
  } = $props();

  const state = new CopyState();
  onDestroy(() => state.dispose());
</script>

<button class="vl-copy" type="button" data-words={words ? '' : undefined} aria-label={words ? undefined : label} onclick={() => state.copy(text)}>
  <Icon name={state.outcome === 'copied' ? 'check' : 'copy'} />
  {#if words}{state.outcome === 'copied' ? 'Copied' : state.outcome === 'failed' ? 'Copy failed' : 'Copy'}{/if}
</button>
<span class="vl-copy-status" role="status">{state.outcome === 'copied' ? 'Copied' : state.outcome === 'failed' ? 'Copy failed' : ''}</span>
