<script lang="ts">
  import { Notice } from 'veil-ui';
  import type { LiveSessionBreakdown } from './update-helpers';
  import './update-session-notice.css';

  const MAX_LISTED = 3;

  let { breakdown }: { readonly breakdown: LiveSessionBreakdown } = $props();

  const listedBusy = $derived(breakdown.busy.slice(0, MAX_LISTED));
  const extraBusy = $derived(Math.max(0, breakdown.busy.length - MAX_LISTED));
</script>

{#if breakdown.busy.length > 0}
  <Notice
    tone="warn"
    title={`${String(breakdown.busy.length)} active ${breakdown.busy.length === 1 ? 'session' : 'sessions'} running`}
  >
    <ul class="eliv-upd-busy-list">
      {#each listedBusy as session (session.id)}
        <li class="eliv-upd-busy-item">
          <span class="eliv-upd-busy-name">{session.title}</span>
          <span class="eliv-upd-busy-state">{session.status === 'waiting' ? 'waiting' : 'working'}</span>
        </li>
      {/each}
      {#if extraBusy > 0}
        <li class="eliv-upd-busy-more">+{String(extraBusy)} more active</li>
      {/if}
    </ul>
    <p class="eliv-upd-busy-foot">
      {#if breakdown.idle.length > 0}
        Restarting stops {breakdown.busy.length === 1 ? 'this session' : 'these sessions'} and
        {String(breakdown.idle.length)} idle
        {breakdown.idle.length === 1 ? 'terminal' : 'terminals'}. Transcripts stay saved.
      {:else}
        Restarting stops live terminals. Transcripts stay saved.
      {/if}
    </p>
  </Notice>
{:else if breakdown.idle.length > 0}
  <p class="eliv-upd-idle-note">
    {String(breakdown.idle.length)} idle {breakdown.idle.length === 1 ? 'session' : 'sessions'} will stop while ELIV
    restarts. Transcripts stay saved.
  </p>
{/if}
