<script lang="ts">
  import { Button, Tag, Time, useToaster } from 'veil-ui';
  import {
    delegationStatePresentation,
    isActiveChild,
    orderChildren,
    summarizeChildCounts,
    useWorkbench,
    type SessionView,
  } from '$core';
  import './delegation-panel.css';

  let { childrenRuns }: { childrenRuns: readonly SessionView[] } = $props();

  const store = useWorkbench();
  const toaster = useToaster();

  let busyId = $state<string | null>(null);
  let stoppingAll = $state(false);

  const ordered = $derived(orderChildren(childrenRuns));
  const summary = $derived(summarizeChildCounts(childrenRuns));
  const finishedLive = $derived(childrenRuns.filter((c) => c.pty_alive && !isActiveChild(c)));

  function isRunning(child: SessionView): boolean {
    const state = child.delegation?.state;
    return state === 'running' || state === 'queued';
  }

  async function runRowAction(id: string, work: Promise<unknown>, okMessage: string, failLabel: string): Promise<void> {
    busyId = id;
    try {
      await work;
      toaster.show(okMessage);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : failLabel);
    } finally {
      busyId = null;
    }
  }

  async function stopFinished(): Promise<void> {
    if (stoppingAll) return;
    stoppingAll = true;
    const targets = finishedLive.map((c) => c.id);
    const results = await Promise.allSettled(targets.map((id) => store.killSession(id)));
    const failed = results.filter((r) => r.status === 'rejected').length;
    stoppingAll = false;
    toaster.show(failed === 0 ? `Stopped ${String(targets.length)}` : `${String(failed)} could not be stopped`);
  }
</script>

<section class="eliv-ss-section">
  <header class="eliv-run-head">
    <h3 class="eliv-ss-heading">Delegations</h3>
    <span class="eliv-run-summary">{summary}</span>
    {#if finishedLive.length > 0}
      <Button variant="ghost" size="sm" icon="stop" busy={stoppingAll} onclick={() => void stopFinished()}>
        Stop ({finishedLive.length})
      </Button>
    {/if}
  </header>

  <div class="eliv-run-list">
    {#each ordered as child (child.id)}
      {@const info = delegationStatePresentation(child)}
      <div class="eliv-run-row">
        <button class="eliv-run-open" type="button" title={child.title} onclick={() => store.selectSession(child.id)}>
          <span class="eliv-run-dot" data-tone={info.tone} data-live={info.live ? '' : undefined}></span>
          <span class="eliv-run-title">{child.title}</span>
        </button>
        <span class="eliv-run-meta">
          <Tag face="mono">{child.profile_name}</Tag>
          <span>{info.label}</span>
          <span aria-hidden="true">·</span>
          <Time value={child.last_activity_at} mode="relative" tip={false} />
        </span>
        {#if isRunning(child)}
          <Button
            variant="ghost"
            size="sm"
            icon="x"
            label="Cancel run"
            busy={busyId === child.id}
            onclick={() =>
              void runRowAction(child.id, store.cancelDelegation(child.id), 'Delegation cancelled', 'Cancel failed')}
          />
        {:else if child.pty_alive}
          <Button
            variant="ghost"
            size="sm"
            icon="stop"
            label="Stop terminal"
            busy={busyId === child.id}
            onclick={() => void runRowAction(child.id, store.killSession(child.id), 'Terminal stopped', 'Stop failed')}
          />
        {/if}
      </div>
    {/each}
  </div>
</section>
