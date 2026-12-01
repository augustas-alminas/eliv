<script lang="ts">
  import { Notice } from 'veil-ui';
  import type { LiveSessionBreakdown } from './update-helpers';
  import './update-session-notice.css';

  const MAX_LISTED = 3;

  let { breakdown }: { readonly breakdown: LiveSessionBreakdown } = $props();

  const listedBusy = $derived(breakdown.busy.slice(0, MAX_LISTED));
  const extraBusy = $derived(Math.max(0, breakdown.busy.length - MAX_LISTED));
  const hasWorking = $derived(breakdown.busy.some((s) => s.status === 'working'));
  const hasWaiting = $derived(breakdown.busy.some((s) => s.status === 'waiting'));
  const mixedBusy = $derived(hasWorking && hasWaiting);

  const busyTitle = $derived.by(() => {
    const n = breakdown.busy.length;
    const noun = n === 1 ? 'session is' : 'sessions are';
    if (mixedBusy) return `${String(n)} ${noun} still active`;
    if (hasWaiting) return `${String(n)} ${noun} waiting for input`;
    return `${String(n)} ${noun} still working`;
  });

  const busySummary = $derived.by(() => {
    const busyRef = breakdown.busy.length === 1 ? 'this session' : 'these sessions';
    if (breakdown.idle.length > 0) {
      const idleNoun = breakdown.idle.length === 1 ? 'session' : 'sessions';
      return `Restarting stops ${busyRef} and ${String(breakdown.idle.length)} idle ${idleNoun}. Transcripts stay saved.`;
    }
    return `Restarting stops ${busyRef}. Transcripts stay saved.`;
  });
</script>

{#if breakdown.busy.length > 0}
  <div class="eliv-upd-session-notice">
    <Notice tone="warn" title={busyTitle}>
      <p class="eliv-upd-busy-copy">{busySummary}</p>
      <ul class="eliv-upd-busy-chips">
        {#each listedBusy as session (session.id)}
          <li class="eliv-upd-busy-chip">
            <span class="eliv-upd-busy-dot" data-state={session.status} aria-hidden="true"></span>
            <span class="eliv-upd-busy-name">{session.title}</span>
            {#if mixedBusy}
              <span class="eliv-upd-busy-state">· {session.status === 'waiting' ? 'Waiting' : 'Working'}</span>
            {/if}
          </li>
        {/each}
        {#if extraBusy > 0}
          <li class="eliv-upd-busy-more">+{String(extraBusy)} more</li>
        {/if}
      </ul>
    </Notice>
  </div>
{:else if breakdown.idle.length > 0}
  <p class="eliv-upd-idle-note">
    {String(breakdown.idle.length)} idle {breakdown.idle.length === 1 ? 'session' : 'sessions'} will stop while ELIV
    restarts. Transcripts stay saved.
  </p>
{/if}
