<script lang="ts">
  import { Button, Time, useToaster } from 'veil-ui';
  import { useWorkbench, type DelegationRunView, type SessionView } from '$core';
  import './delegation-panel.css';

  let { session }: { session: SessionView } = $props();

  const store = useWorkbench();
  const toaster = useToaster();

  const PROMPT_CLAMP_CHARS = 280;
  const PROMPT_CLAMP_LINES = 6;

  let detail = $state<DelegationRunView | null>(null);
  let cancelling = $state(false);
  let promptOpen = $state(false);

  const run = $derived(session.delegation);
  const isActive = $derived(run?.state === 'running' || run?.state === 'queued');
  const prompt = $derived(run?.prompt ?? '');
  const longPrompt = $derived(
    prompt.length > PROMPT_CLAMP_CHARS || prompt.split('\n').length > PROMPT_CLAMP_LINES,
  );
  const followUps = $derived((detail?.run_id === session.id ? detail.messages : []).filter((m) => m.seq > 0));

  $effect(() => {
    const id = session.id;
    void store.delegationRevision;
    void store.api
      .getDelegation(id)
      .then((res) => {
        if (session.id === id) detail = res;
      })
      .catch(() => {
        // Keep the last loaded snapshot.
      });
  });

  async function cancelRun(): Promise<void> {
    if (cancelling) return;
    cancelling = true;
    try {
      await store.cancelDelegation(session.id);
      toaster.show('Delegation cancelled');
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Cancel failed');
    } finally {
      cancelling = false;
    }
  }
</script>

{#if run !== null}
  <section class="eliv-ss-section">
    <header class="eliv-run-head">
      <h3 class="eliv-ss-heading">Task</h3>
      {#if isActive}
        <Button variant="ghost" size="sm" icon="x" busy={cancelling} onclick={() => void cancelRun()}>Cancel</Button>
      {/if}
    </header>
    <p class="eliv-run-prompt" data-clamped={longPrompt && !promptOpen ? '' : undefined}>{prompt}</p>
    {#if longPrompt}
      <button class="eliv-run-more" type="button" onclick={() => (promptOpen = !promptOpen)}>
        {promptOpen ? 'Show less' : 'Show all'}
      </button>
    {/if}
    <div class="eliv-run-facts">
      <span>Started <Time value={run.started_at} mode="relative" tip={false} /></span>
      {#if run.finished_at !== null}
        <span aria-hidden="true">·</span>
        <span>Ended <Time value={run.finished_at} mode="relative" tip={false} /></span>
      {/if}
    </div>
    {#if run.user_stepped_in}
      <p class="eliv-run-note">You typed into this run while it worked.</p>
    {/if}
    {#if run.state === 'failed' && session.error_message !== null && session.error_message !== ''}
      <p class="eliv-run-error">{session.error_message}</p>
    {:else if run.state === 'replied'}
      <p class="eliv-run-note">What you type here now isn't sent to the parent.</p>
    {/if}
  </section>

  {#if followUps.length > 0}
    <section class="eliv-ss-section">
      <h3 class="eliv-ss-heading">Parent messages</h3>
      <div class="eliv-run-msgs">
        {#each followUps as msg (msg.id)}
          <div class="eliv-run-msg">
            <span class="eliv-run-msg-body">{msg.body}</span>
            <span class="eliv-run-msg-meta" title={msg.delivered_via ?? undefined}>
              {msg.delivered_at === null ? 'queued' : 'delivered'} ·
              <Time value={msg.delivered_at ?? msg.created_at} mode="relative" tip={false} />
            </span>
          </div>
        {/each}
      </div>
    </section>
  {/if}
{/if}
