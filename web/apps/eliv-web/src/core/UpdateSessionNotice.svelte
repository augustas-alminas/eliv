<script lang="ts">
  import { Notice } from 'veil-ui';
  import type { SessionView } from './types';
  import type { LiveSessionBreakdown } from './update-helpers';
  import './update-session-notice.css';

  const MAX_LISTED = 3;

  let {
    breakdown,
    onselect,
  }: {
    readonly breakdown: LiveSessionBreakdown;
    readonly onselect?: (sessionId: string) => void;
  } = $props();

  const listedBusy = $derived(breakdown.busy.slice(0, MAX_LISTED));
  const extraBusy = $derived(Math.max(0, breakdown.busy.length - MAX_LISTED));
  const mixedBusy = $derived(
    Number(breakdown.waitingCount > 0) + Number(breakdown.workingCount > 0) + Number(breakdown.shellCount > 0) > 1,
  );

  function chipDotState(session: SessionView): string {
    if (session.harness === 'shell') return 'shell';
    return session.status;
  }

  function chipStateLabel(session: SessionView): string {
    if (session.status === 'waiting') return 'Waiting';
    if (session.status === 'starting') return 'Starting';
    if (session.harness === 'shell') return 'Shell';
    return 'Working';
  }

  const busyTitle = $derived.by(() => {
    const n = breakdown.busy.length;
    const noun = n === 1 ? 'session is' : 'sessions are';
    if (mixedBusy) return `${String(n)} ${noun} still active`;
    if (breakdown.waitingCount > 0) return `${String(n)} ${noun} waiting for input`;
    if (breakdown.workingCount > 0) return `${String(n)} ${noun} still working`;
    return `${String(n)} live ${n === 1 ? 'shell is' : 'shells are'} open`;
  });

  const busySummary = $derived.by(() => {
    const idleCount = breakdown.idle.length;
    const hasAgents = breakdown.waitingCount > 0 || breakdown.workingCount > 0 || idleCount > 0;
    const savedTail = breakdown.shellCount > 0 ? ' Agent transcripts stay saved.' : ' Transcripts stay saved.';
    if (mixedBusy) {
      const parts: string[] = [];
      if (breakdown.waitingCount > 0) parts.push(`${String(breakdown.waitingCount)} waiting`);
      if (breakdown.workingCount > 0) parts.push(`${String(breakdown.workingCount)} working`);
      if (breakdown.shellCount > 0) {
        parts.push(`${String(breakdown.shellCount)} ${breakdown.shellCount === 1 ? 'shell' : 'shells'}`);
      }
      if (idleCount > 0) parts.push(`${String(idleCount)} idle`);
      return `${parts.join(', ')} will stop on restart.${hasAgents ? savedTail : ''}`;
    }
    if (breakdown.shellCount > 0) {
      const shellRef = breakdown.shellCount === 1 ? 'this shell' : `all ${String(breakdown.shellCount)} shells`;
      if (idleCount > 0) {
        const idleNoun = idleCount === 1 ? 'session' : 'sessions';
        return `Restarting stops ${shellRef} and ${String(idleCount)} idle ${idleNoun}. Agent transcripts stay saved.`;
      }
      return `Restarting stops ${shellRef}. Running commands inside will exit.`;
    }
    const busyRef = breakdown.busy.length === 1 ? 'this session' : `all ${String(breakdown.busy.length)} sessions`;
    if (idleCount > 0) {
      const idleNoun = idleCount === 1 ? 'session' : 'sessions';
      return `Restarting stops ${busyRef} and ${String(idleCount)} idle ${idleNoun}. Transcripts stay saved.`;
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
          <li class="eliv-upd-busy-chip-wrap">
            {#if onselect !== undefined}
              <button
                type="button"
                class="eliv-upd-busy-chip"
                title={`Open ${session.title}`}
                onclick={() => onselect(session.id)}
              >
                <span class="eliv-upd-busy-dot" data-state={chipDotState(session)} aria-hidden="true"></span>
                <span class="eliv-upd-busy-name">{session.title}</span>
                {#if mixedBusy}
                  <span class="eliv-upd-busy-state">· {chipStateLabel(session)}</span>
                {/if}
              </button>
            {:else}
              <span class="eliv-upd-busy-chip">
                <span class="eliv-upd-busy-dot" data-state={chipDotState(session)} aria-hidden="true"></span>
                <span class="eliv-upd-busy-name">{session.title}</span>
                {#if mixedBusy}
                  <span class="eliv-upd-busy-state">· {chipStateLabel(session)}</span>
                {/if}
              </span>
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
