<script lang="ts">
  import { Badge, Icon, Search, Time } from 'veil-ui';
  import { useWorkbench } from '$core';

  const store = useWorkbench();
  let runQuery = $state('');

  const waitingSessionsCount = $derived(store.waitingSessions.length);
  const filteredRuns = $derived.by(() => {
    const q = runQuery.trim().toLowerCase();
    if (q === '') return store.workflows.runs;
    return store.workflows.runs.filter(
      (r) => r.trigger_summary.toLowerCase().includes(q) || r.status.toLowerCase().includes(q),
    );
  });
</script>

<aside class="eliv-wf-rail" aria-label="Workflows navigation">
  <div class="eliv-wf-rail-top">
    <button type="button" class="eliv-wf-back-btn" onclick={() => store.openOverview()}>
      <Icon name="arrow-left" />
      <span>Sessions</span>
      {#if waitingSessionsCount > 0}
        <Badge value={waitingSessionsCount} tone="accent" />
      {/if}
    </button>
    <button
      type="button"
      class="eliv-wf-back-btn"
      title="Workflows settings"
      aria-label="Workflows settings"
      onclick={() => store.openSettings('workflows')}
    >
      <Icon name="sliders" />
    </button>
  </div>

  <nav class="eliv-wf-rail-nav" aria-label="Workflows sections">
    <button
      type="button"
      class="eliv-wf-nav-btn"
      data-active={store.workflows.section === 'actions' ? '' : undefined}
      onclick={() => (store.workflows.section = 'actions')}
    >
      <Icon name="play" />
      <span>Run Action</span>
    </button>
    <button
      type="button"
      class="eliv-wf-nav-btn"
      data-active={store.workflows.section === 'automations' ? '' : undefined}
      onclick={() => (store.workflows.section = 'automations')}
    >
      <Icon name="clock" />
      <span>Automations</span>
    </button>
    <button
      type="button"
      class="eliv-wf-nav-btn"
      data-active={store.workflows.section === 'studio' ? '' : undefined}
      onclick={() => (store.workflows.section = 'studio')}
    >
      <Icon name="layers" />
      <span>Templates &amp; Studio</span>
    </button>
  </nav>

  <div class="eliv-wf-rail-runs-head">
    <div class="eliv-wf-rail-label">
      <span>Workflow Runs</span>
      {#if store.workflows.pendingApprovals.length > 0}
        <Badge value={store.workflows.pendingApprovals.length} tone="accent" />
      {/if}
    </div>
    <Search bind:value={runQuery} label="Search workflow runs" placeholder="Filter runs…" />
  </div>

  <div class="eliv-wf-rail-runs">
    {#if filteredRuns.length === 0}
      <p class="eliv-wf-sub" style:padding="8px">No workflow runs yet.</p>
    {:else}
      {#each filteredRuns as run (run.id)}
        <button
          type="button"
          class="eliv-wf-run-item"
          data-active={store.workflows.section === 'run' && store.workflows.selectedRunId === run.id ? '' : undefined}
          onclick={() => void store.workflows.loadRunDetail(run.id)}
        >
          <span class="eliv-wf-run-top">
            <span class="eliv-wf-dot" data-status={run.status}></span>
            <span class="eliv-wf-run-title">{run.trigger_summary}</span>
          </span>
          <span class="eliv-wf-run-meta">
            <span>{run.status.replaceAll('_', ' ')}</span>
            <Time value={run.started_at} mode="relative" tip={false} />
          </span>
        </button>
      {/each}
    {/if}
  </div>
</aside>
